// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Agent, BoardTask } from '../types'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const calls: Array<{ method: string; params: Record<string, unknown> }> = []
let listed: BoardTask[] = []
/** Set by a test that wants `task.dispatch` to stay unanswered. */
let hangDispatch = false
let refusePrompt = false
let refuseReview = false
let sessions: Array<Record<string, unknown>> = []
let settings: Record<string, unknown> = {}
vi.mock('../tauri', () => ({
  rpc: vi.fn(async (method: string, params: Record<string, unknown>) => {
    calls.push({ method, params })
    if (method === 'task.list') return { tasks: listed }
    if (method === 'settings.get') return settings
    if (method === 'session.get') return { ...sessions.find((item) => item.id === params.sessionId), messages: [{ id: 'm1', role: 'assistant', turnId: 't1', content: 'The tests pass now.' }], files: [{ path: 'a.ts', turnId: 't1' }, { path: 'b.ts', turnId: 't1' }, { path: 'b.ts', turnId: 't1' }, { path: 'old.ts', turnId: 't0' }] }
    if (method === 'task.runs') return { runs: params.taskId === 'rev-1' ? [{ id: 'run-1', taskId: 'rev-1', attempt: 1, state: 'awaiting_review', sessionId: 's1' }] : [] }
    if (method === 'task.get') return { task: { ...listed.find((item) => item.id === params.taskId), state: 'running', version: 7 } }
    if (method === 'task.review' && refuseReview) throw new Error('The task changed elsewhere.')
    if (method === 'task.review') return { task: { ...listed[0], version: 2 } }
    if (method === 'session.prompt' && refusePrompt) throw new Error('The conversation is busy.')
    if (method === 'automation.preview') return { utc: ['2026-10-26T09:00:00.000Z', '2026-10-27T09:00:00.000Z'], local: [] }
    if (method === 'task.unassign' || method === 'task.reorder') return { task: { ...listed.find((item) => item.id === params.taskId), version: 4 } }
    if (method === 'task.image') return { dataUrl: 'data:image/png;base64,AAAA' }
    if (method === 'task.create') return { task: { ...base('new-1', 'unassigned'), title: String(params.title) } }
    if (method === 'task.update') return { task: { ...(listed.find((item) => item.id === params.taskId) as BoardTask), title: String(params.title), version: 3 } }
    if (method === 'task.dispatch' && hangDispatch) return new Promise(() => undefined)
    if (method === 'task.dispatch') return { task: { ...base('new-1', 'running'), assigneeAgentId: params.assigneeAgentId }, disposition: 'started', queuePosition: null, reason: null, replayed: false }
    return {}
  }),
  listenForDaemonEvents: vi.fn(async () => () => undefined),
  stagePromptAttachment: vi.fn(async () => 'C:/staged/shot.png'),
}))
const { TasksView } = await import('./TasksView')
const { formatHourMinute } = await import('./clock')
const { joinTask, splitTask } = await import('./TaskForm')

const agent = (id: string, name: string): Agent => ({ id, name, color: '#82aaff', runtimeId: 'runtime-codex', sortOrder: 0, archived: false } as Agent)
const AGENTS = [agent('a1', 'Codex'), agent('a2', 'Claude')]
function base(id: string, state: BoardTask['state'], extra: Partial<BoardTask> = {}): BoardTask {
  return { id, title: `Task ${id}`, brief: '', doneGoal: '', reportBack: '', projectId: null, assigneeAgentId: null, supervisionPolicy: 'report_only', state, version: 1, createdAt: '2026-10-21T10:00:00Z', updatedAt: '2026-10-21T10:00:00Z', ...extra }
}

let root: Root
let host: HTMLDivElement
beforeEach(() => {
  calls.length = 0
  listed = []
  hangDispatch = false
  refusePrompt = false
  refuseReview = false
  sessions = []
  settings = {}
  host = document.createElement('div'); document.body.appendChild(host); root = createRoot(host)
  if (!URL.createObjectURL) Object.defineProperty(URL, 'createObjectURL', { configurable: true, value: () => 'blob:preview' })
  if (!URL.revokeObjectURL) Object.defineProperty(URL, 'revokeObjectURL', { configurable: true, value: () => undefined })
})
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.querySelectorAll('.select-menu').forEach((node) => node.remove()) })

const flush = async () => { await act(async () => { await Promise.resolve(); await new Promise((resolve) => setTimeout(resolve, 0)) }) }
const mount = async () => {
  act(() => root.render(<TasksView agents={AGENTS} projects={[]} runtimes={[]} sessions={sessions as never} permissions={[]} connected onBack={() => undefined} onOpenSession={() => undefined} />))
  await flush()
}
const dialog = () => document.body.querySelector<HTMLElement>('[role="dialog"]')!
const button = (label: string, within: ParentNode = document.body) => [...within.querySelectorAll<HTMLButtonElement>('button')].find((item) => item.textContent?.trim() === label)!
const type = (input: HTMLInputElement | HTMLTextAreaElement, value: string) => act(() => {
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value')?.set?.call(input, value)
  input.dispatchEvent(new Event('input', { bubbles: true }))
})
const choose = async (trigger: string, option: string) => {
  act(() => dialog().querySelector<HTMLButtonElement>(`.select-trigger[aria-label^="${trigger}"]`)!.click())
  act(() => [...document.body.querySelectorAll<HTMLElement>('.select-option')].find((item) => item.textContent?.includes(option))!.click())
  await flush()
}
const last = (method: string) => [...calls].reverse().find((call) => call.method === method)

describe('Tasks page forms', () => {
  it('saves a repeating task with its employee, an image and a time limit, and shows the missed-run note', async () => {
    await mount()
    act(() => button('New task', host).click())
    await flush()
    type(dialog().querySelector<HTMLTextAreaElement>('textarea[data-dialog-initial-focus]')!, 'Nightly check')
    expect(dialog().textContent).not.toContain('Runs only while Retinue is open')
    await choose('When', 'Repeat')
    expect(dialog().textContent).toContain('Runs only while Retinue is open and this computer is on and awake.')
    expect(dialog().textContent).toContain('skipped, not run late')
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 450)) })
    expect(dialog().textContent).toContain('Next: ')
    expect(button('Add task', dialog()).disabled).toBe(true)
    expect(dialog().textContent).toContain('Choose the employee that runs this task.')
    await choose('Employee', 'Claude')
    act(() => button('Add details', dialog()).click())
    await flush()
    await choose('Stop a run after', '2 hours')
    const form = dialog().querySelector('.task-form')!
    const paste = new Event('paste', { bubbles: true, cancelable: true }) as Event & { clipboardData?: unknown }
    paste.clipboardData = { files: [new File([new Uint8Array([1, 2, 3])], 'shot.png', { type: 'image/png' })], items: [] }
    await act(async () => { form.dispatchEvent(paste); await new Promise((resolve) => setTimeout(resolve, 20)) })
    expect(dialog().querySelectorAll('.composer-attachment')).toHaveLength(1)
    act(() => button('Add task', dialog()).click())
    await flush()
    const created = last('task.create')!.params
    expect(created).toMatchObject({ title: 'Nightly check', projectId: null, maxRuntimeSecs: 7200, scheduleAgentId: 'a2', attachments: [{ path: 'C:/staged/shot.png', name: 'shot.png' }] })
    expect((created.schedule as { kind: string; cron: string }).kind).toBe('cron')
    expect((created.schedule as { cron: string }).cron).toBe('0 9 * * *')
    expect(last('task.dispatch')).toBeUndefined()
  })

  // 2026-11-01: the drop shows on the board at once. The card reads "Starting"
  // before `task.dispatch` answers, and the daemon's own row replaces it.
  it('opens a new task for the employee it was asked for, and an ordinary one for nobody', async () => {
    act(() => root.render(<TasksView newTaskFor="a2" agents={AGENTS} projects={[]} runtimes={[]} sessions={[]} permissions={[]} connected onBack={() => undefined} onOpenSession={() => undefined} />))
    await flush()
    expect(dialog().textContent).toContain('Claude')
    act(() => dialog().querySelector<HTMLButtonElement>('[aria-label="Close"]')!.click()); await flush()
    expect(document.body.querySelector('[role="dialog"]')).toBeNull()
    act(() => button('New task').click()); await flush()
    expect(dialog().textContent).not.toContain('Claude')
  })

  it.each([
    ['the limit of one is reached', {}, 'The task limit is reached, with 1 running. This waits for a free slot.'],
    ['two may run at once', { 'task.concurrency.max': 2 }, 'Claude is free and starts at once.'],
    ['tasks are paused', { 'task.concurrency.max': 2, 'task.globalPaused': true }, 'Tasks are paused.'],
  ])('says when a task for a free employee starts: %s', async (_, set, note) => {
    listed = [base('busy', 'running', { assigneeAgentId: 'a1' })]
    settings = set
    await mount()
    act(() => button('New task', host).click())
    await flush()
    type(dialog().querySelector<HTMLTextAreaElement>('textarea[data-dialog-initial-focus]')!, 'Write the notes')
    await choose('Employee', 'Claude')
    expect(dialog().querySelector('.task-hint')?.textContent).toContain(note)
    expect(dialog().textContent?.includes('at once')).toBe(note.includes('at once'))
  })

  it('shows a task as starting on the employee lane before the dispatch answers', async () => {
    hangDispatch = true
    await mount()
    act(() => button('New task', host).click())
    await flush()
    type(dialog().querySelector<HTMLTextAreaElement>('textarea[data-dialog-initial-focus]')!, 'Start me now')
    await choose('Employee', 'Codex')
    act(() => button('Add and start', dialog()).click())
    await flush()
    expect(last('task.dispatch')).toBeTruthy()
    expect(host.querySelector('.delegate-chips')?.textContent).toContain('Start me now')
    expect(host.querySelector('.delegate-chips')?.textContent).toContain('Starting')
    // The draft lane is empty: the task already sits with its bot.
    expect(host.querySelectorAll('.delegate-draft')).toHaveLength(0)
  })

  it('creates and starts a task straight away when "Now" and an employee are chosen', async () => {
    await mount()
    act(() => button('New task', host).click())
    await flush()
    type(dialog().querySelector<HTMLTextAreaElement>('textarea[data-dialog-initial-focus]')!, 'Do it now')
    await choose('Employee', 'Codex')
    expect(button('Add and start', dialog())).toBeTruthy()
    act(() => button('Add and start', dialog()).click())
    await flush()
    expect(last('task.create')!.params).toMatchObject({ title: 'Do it now', schedule: null, scheduleAgentId: null })
    expect(last('task.dispatch')!.params).toMatchObject({ taskId: 'new-1', assigneeAgentId: 'a1' })
  })

  it('opens a draft in the editor with its images and schedule, keeps images by id, and lists scheduled tasks apart from drafts', async () => {
    listed = [
      base('draft-1', 'unassigned', { title: 'Write notes', brief: 'Summarise', images: [{ id: 'img-1', name: 'before.png', mediaType: 'image/png' }], maxRuntimeSecs: 3600 }),
      base('sched-1', 'unassigned', { title: 'Every morning', schedule: { kind: 'cron', cron: '0 9 * * 1-5', timezone: 'UTC' }, scheduleAgentId: 'a1', scheduleState: 'active', scheduleNextAt: '2026-10-26T09:00:00.000Z', scheduleLastOutcome: 'skipped_late' }),
    ]
    await mount()
    expect(host.querySelectorAll('.delegate-draft')).toHaveLength(1)
    expect(host.querySelector('.delegate-scheduled-card')!.textContent).toContain('Every morning')
    expect(host.querySelector('.delegate-scheduled-card')!.textContent).toContain(`Weekdays at ${formatHourMinute('09:00')}`)
    expect(host.querySelector('.delegate-scheduled-card')!.textContent).toContain('Skipped: more than five minutes late')
    act(() => host.querySelector<HTMLButtonElement>('.delegate-draft-main')!.click())
    await flush()
    expect(dialog().querySelector<HTMLTextAreaElement>('textarea[data-dialog-initial-focus]')!.value).toBe('Write notes\n\nSummarise')
    expect(dialog().querySelectorAll('.composer-attachment')).toHaveLength(1)
    expect(dialog().querySelector('.composer-attachment img')!.getAttribute('src')).toBe('data:image/png;base64,AAAA')
    type(dialog().querySelector<HTMLTextAreaElement>('textarea[data-dialog-initial-focus]')!, 'Write the notes\nSummarise it')
    act(() => button('Save', dialog()).click())
    await flush()
    expect(last('task.update')!.params).toMatchObject({ taskId: 'draft-1', expectedVersion: 1, title: 'Write the notes', brief: 'Summarise it', maxRuntimeSecs: 3600, attachments: [{ id: 'img-1' }], schedule: null })
    act(() => host.querySelector<HTMLButtonElement>('.delegate-scheduled-card')!.click())
    await flush()
    expect(dialog().textContent).toContain('Last time: Skipped: more than five minutes late.')
    expect(dialog().querySelector('.select-trigger[aria-label^="When"]')!.textContent).toContain('Repeat')
  })
})

describe('Tasks page, 22 December 2026', () => {
  const press = (init: KeyboardEventInit) => act(async () => { dialog().querySelector('textarea')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true, ...init })) })

  it('says an employee in a conversation is working, not free', async () => {
    sessions = [{ id: 's1', agentId: 'a2', runtimeId: 'r', state: 'working', title: 'Fix the parser' }]
    await mount()
    const lanes = [...host.querySelectorAll('.delegate-lane')].map((lane) => lane.textContent)
    expect(lanes[1]).toContain('Working · Fix the parser')
    expect(lanes[1]).not.toContain('Free')
    expect(lanes[0]).toContain('Free')
    expect(host.querySelector('h1')?.textContent).toBe('Tasks')
    expect(host.textContent).not.toContain('Kanban')
  })

  it('adds with Enter, and adds and starts with Ctrl+Enter only once an employee is chosen', async () => {
    await mount()
    act(() => button('New task', host).click())
    await flush()
    type(dialog().querySelector('textarea')!, 'Write the notes\nFor the 2.1 release.')
    await press({ ctrlKey: true })
    expect(last('task.create')).toBeUndefined()
    expect(dialog().textContent).toContain('Choose an employee to start it now.')
    await choose('Employee', 'Codex')
    await press({})
    await flush()
    expect(last('task.create')!.params).toMatchObject({ title: 'Write the notes', brief: 'For the 2.1 release.' })
    expect(last('task.dispatch')).toBeUndefined()
  })

  it('keeps every word of a long first line, and gives it back when the task is edited', () => {
    const long = Array.from({ length: 40 }, (_, index) => `word${index}`).join(' ')
    const { title, brief } = splitTask(long)
    expect(title.length).toBeLessThanOrEqual(120)
    expect(title.endsWith('…')).toBe(true)
    expect(brief).toBe(long)
    expect(joinTask(title, brief)).toBe(long)
    expect(splitTask(joinTask('Short', 'The rest'))).toEqual({ title: 'Short', brief: 'The rest' })
  })

  it('shows the reply and the changed files in a review, and sends it back with a message', async () => {
    listed = [base('rev-1', 'awaiting_review', { assigneeAgentId: 'a1', doneGoal: 'The suite is green' })]
    sessions = [{ id: 's1', agentId: 'a1', runtimeId: 'r', state: 'idle', title: 'Fix it' }]
    await mount()
    act(() => host.querySelector<HTMLButtonElement>('.delegate-chip')!.click())
    await flush(); await flush()
    expect(dialog().textContent).toContain('The tests pass now.')
    expect(dialog().textContent).toContain('2 files changed')
    expect(dialog().textContent).toContain('The suite is green')
    act(() => button('Send back…', dialog()).click())
    type(dialog().querySelector('textarea')!, 'Add a test for the empty case.')
    refusePrompt = true
    await act(async () => button('Send back', dialog()).click())
    await flush()
    expect(last('task.review')).toBeUndefined()
    expect(dialog().querySelector('[role="alert"]')).not.toBeNull()
    refusePrompt = false
    await act(async () => button('Send back', dialog()).click())
    await flush()
    expect(last('session.prompt')!.params).toEqual({ sessionId: 's1', text: 'Add a test for the empty case.' })
    expect(last('task.review')!.params).toMatchObject({ taskId: 'rev-1', runId: 'run-1', decision: 'needs_changes', evidence: 'Add a test for the empty case.', expectedVersion: 7 })
  })

  it('does not send the same message twice when only the review failed', async () => {
    listed = [base('rev-1', 'awaiting_review', { assigneeAgentId: 'a1' })]
    sessions = [{ id: 's1', agentId: 'a1', runtimeId: 'r', state: 'idle', title: 'Fix it' }]
    await mount()
    act(() => host.querySelector<HTMLButtonElement>('.delegate-chip')!.click())
    await flush(); await flush()
    act(() => button('Send back…', dialog()).click())
    type(dialog().querySelector('textarea')!, 'Add a test for the empty case.')
    refuseReview = true
    await act(async () => button('Send back', dialog()).click())
    await flush()
    expect(dialog().querySelector('[role="alert"]')).not.toBeNull()
    refuseReview = false
    await act(async () => button('Send back', dialog()).click())
    await flush()
    expect(calls.filter((call) => call.method === 'session.prompt')).toHaveLength(1)
    expect(calls.filter((call) => call.method === 'task.review')).toHaveLength(2)
  })

  it('moves a queued task to another employee, or to the front of its line', async () => {
    listed = [base('q-1', 'queued', { assigneeAgentId: 'a1', queuePosition: 0 }), base('q-2', 'queued', { assigneeAgentId: 'a1', queuePosition: 1 })]
    await mount()
    const open = async () => { act(() => [...host.querySelectorAll<HTMLButtonElement>('.delegate-chip')].find((chip) => chip.textContent?.includes('q-2'))!.click()); await flush() }
    await open()
    expect(dialog().textContent).toContain('2nd in line for Codex.')
    await act(async () => button('Do this next', dialog()).click())
    await flush()
    expect(last('task.reorder')!.params).toMatchObject({ taskId: 'q-2', beforeTaskId: 'q-1' })
    await choose('Move to', 'Claude')
    expect(calls.map((call) => call.method).filter((method) => method === 'task.unassign' || method === 'task.dispatch')).toEqual(['task.unassign', 'task.dispatch'])
    expect(last('task.dispatch')!.params).toMatchObject({ assigneeAgentId: 'a2' })
  })
})

it('opens on the task it was asked for, and its files open the changes', async () => {
  listed = [{ ...base('rev-1', 'awaiting_review'), assigneeAgentId: 'a1' } as BoardTask]
  sessions = [{ id: 's1', agentId: 'a1', state: 'completed' }]
  const onReviewChanges = vi.fn(), onOpenSession = vi.fn()
  act(() => root.render(<TasksView openTask={{ id: 'rev-1' }} onReviewChanges={onReviewChanges} agents={AGENTS} projects={[]} runtimes={[]} sessions={sessions as never} permissions={[]} connected onBack={() => undefined} onOpenSession={onOpenSession} />))
  await flush(); await flush(); await flush()
  act(() => dialog().querySelector<HTMLButtonElement>('.task-result-files')!.click())
  expect(onReviewChanges).toHaveBeenCalledWith('s1')
  expect(onOpenSession).not.toHaveBeenCalled()
})
