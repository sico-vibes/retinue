// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'

const rpc = vi.hoisted(() => vi.fn())
const daemon = vi.hoisted(() => ({ emit: (_: { type: string; payload: object }) => {} }))
vi.mock('../../tauri', async (original) => ({ ...await original<object>(), rpc, listenForDaemonEvents: async (listener: typeof daemon.emit) => { daemon.emit = listener; return () => undefined } }))
vi.mock('../../blob/BlobCanvas', () => ({ BlobCanvas: () => null }))
;(globalThis as unknown as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true
const { GroupView } = await import('./GroupView')

const agents = [{ id: 'mira', name: 'Mira', color: 'blue' }, { id: 'ada', name: 'Ada', color: 'mint' }]
const members = [{ agentId: 'mira', name: 'Mira', archived: false, lead: true, addedAt: '', conversationId: 's-mira', state: 'working' }, { agentId: 'ada', name: 'Ada', archived: false, lead: false, addedAt: '', conversationId: 's-ada', state: 'queued' }]
const base = { id: 'g', name: 'Design', projectId: 'p', leadAgentId: 'mira', archived: false, createdAt: '', members }
const thread = [{ seq: 1, id: 'm1', groupId: 'g', authorKind: 'owner', text: '@Ada draw it', createdAt: '2026-12-22T10:00:00Z' }, { seq: 2, id: 'm2', groupId: 'g', authorKind: 'system', text: "Ada's turn failed: no network.", createdAt: '2026-12-22T10:01:00Z', memberSessionId: 's-ada', turnId: 't' }]

describe('a group page', () => {
  let root: Root | null = null
  let host: HTMLElement
  afterEach(async () => { await act(async () => root?.unmount()); document.body.innerHTML = ''; rpc.mockReset() })
  const mount = async (group: object, messages: object[] = thread, props: object = {}) => {
    rpc.mockImplementation(async (method: string, params: { text?: string }) => method === 'group.get' ? { group } : method === 'group.messages' ? { messages } : method === 'group.send' ? { message: { seq: 3, id: 'm3', groupId: 'g', authorKind: 'owner', text: params.text, createdAt: '2026-12-22T10:02:00Z' }, woken: [] } : {})
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    const onOpenSession = vi.fn()
    await act(async () => { root!.render(<GroupView groupId="g" agents={agents as never} projects={[]} connected onOpenSession={onOpenSession} onOpenLink={() => undefined} onClosed={() => undefined} onError={() => undefined} {...props} />) })
    await act(async () => { await Promise.resolve() })
    return onOpenSession
  }
  const button = (name: string) => [...host.querySelectorAll('button')].find((item) => item.textContent === name)!

  it('says who is working and who is next above the composer, and opens their conversation', async () => {
    const open = await mount(base)
    const row = host.querySelector('.group-presence')!
    // The words change with every step, so a screen reader hears only who is working, beside it.
    expect(host.querySelector('.group-composer-wrap > [role="status"]')?.textContent).toBe('Mira is working, Ada is next')
    expect([...row.children].map((item) => item.querySelector('.working-who') ? `${item.querySelector('.working-who')!.textContent} ${item.querySelector('.working-words')!.textContent}` : item.textContent)).toEqual(['Mira is working', 'Ada is next'])
    await act(async () => { (row.children[1] as HTMLElement).click() })
    expect(open).toHaveBeenCalledWith('s-ada')
  })

  it('offers Retry and Open conversation on a failed turn, and asks only that member again', async () => {
    const open = await mount(base)
    expect(host.querySelector('.tone-note[data-tone="danger"]')?.textContent).toContain("Ada's turn failed")
    await act(async () => { button('Open conversation').click() })
    expect(open).toHaveBeenCalledWith('s-ada')
    await act(async () => { button('Retry').click() })
    expect(rpc).toHaveBeenCalledWith('group.send', { groupId: 'g', text: '@Ada draw it', clientMessageId: expect.stringMatching(/^m-/) })
  })

  it('shows a chip for everyone the draft names, and the same notice when there is no lead', async () => {
    await mount({ ...base, leadAgentId: null })
    expect(host.querySelector('.tone-note[data-tone="warning"]')?.textContent).toContain('no lead')
    const field = host.querySelector('textarea')!
    await act(async () => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field, '@Ada and @Mira look'); field.dispatchEvent(new Event('input', { bubbles: true })) })
    expect([...host.querySelectorAll('.composer-tag-name')].map((item) => item.textContent)).toEqual(['Ada', 'Mira'])
  })

  const asked = { seq: 1, id: 'q1', groupId: 'g', authorKind: 'owner', text: '@everyone ready?', createdAt: '2026-12-22T10:00:00Z', receipts: [{ messageId: 'q1', agentId: 'mira', state: 'queued' }, { messageId: 'q1', agentId: 'ada', state: 'queued' }], reactions: [] }
  const send = async (type: string, payload: object) => act(async () => { daemon.emit({ type, payload: { groupId: 'g', ...payload } }) })

  it('shows who has seen a message as it happens, without loading the thread again', async () => {
    await mount(base, [asked])
    expect(host.querySelector('.group-seen')?.textContent).toBe('Not seen yet')
    const loads = () => rpc.mock.calls.filter(([method]) => method === 'group.messages').length
    const before = loads()
    await send('group.receipt', { messageId: 'q1', agentId: 'mira', state: 'working', turnId: 't1', seenAt: '2026-12-22T10:00:01Z' })
    expect(host.querySelector('.group-seen')?.textContent).toBe('Seen by 1 of 2')
    await send('group.receipt', { messageId: 'q1', agentId: 'ada', state: 'passed', turnId: 't2', seenAt: '2026-12-22T10:00:02Z' })
    expect(host.querySelector('.group-seen')?.textContent).toBe('Seen by Mira and Ada · Ada had nothing to add')
    await send('group.reaction', { messageId: 'q1', authorKind: 'agent', agentId: 'ada', emoji: '👍', on: true })
    expect(host.querySelector('.group-seen')?.textContent, 'the reaction is the answer').toBe('Seen by Mira and Ada')
    expect(loads()).toBe(before)
  })

  it('adds your reaction at once, sends it once, and takes it back when the daemon refuses', async () => {
    await mount(base, [{ ...asked, reactions: [{ authorKind: 'agent', agentId: 'ada', emoji: '👍' }] }])
    const pill = () => host.querySelector<HTMLButtonElement>('.group-reaction')!
    expect([pill().getAttribute('aria-pressed'), pill().title]).toEqual(['false', 'Ada'])
    await act(async () => { pill().click() })
    expect([pill().getAttribute('aria-pressed'), pill().title, pill().textContent]).toEqual(['true', 'You, Ada', '👍2'])
    await send('group.reaction', { messageId: 'q1', authorKind: 'owner', agentId: null, emoji: '👍', on: true })
    expect(pill().textContent, 'its own event does not count twice').toBe('👍2')
    expect(rpc).toHaveBeenCalledWith('group.reaction.set', { groupId: 'g', messageId: 'q1', emoji: '👍', on: true })
    rpc.mockRejectedValueOnce(new Error('no'))
    await act(async () => { pill().click() })
    expect(pill().getAttribute('aria-pressed')).toBe('true')
  })

  it('keeps one moving mark, says each step after the name, and names the question a later reply answers', async () => {
    const working = { ...base, members: members.map((member) => ({ ...member, state: 'working' })) }
    const replies = [
      { ...asked, receipts: [{ messageId: 'q1', agentId: 'ada', state: 'replied', turnId: 't2', seenAt: 'x' }] },
      { seq: 2, id: 'a0', groupId: 'g', authorKind: 'agent', agentId: 'mira', agentName: 'Mira', text: 'Between.', createdAt: '2026-12-22T10:01:00Z' },
      { seq: 3, id: 'a1', groupId: 'g', authorKind: 'agent', agentId: 'ada', agentName: 'Ada', text: 'Ready.', turnId: 't2', createdAt: '2026-12-22T10:02:00Z' },
      { seq: 4, id: 'a2', groupId: 'g', authorKind: 'agent', agentId: 'ada', agentName: 'Ada', text: 'One more thing.', createdAt: '2026-12-22T10:03:00Z' },
    ]
    await mount(working, replies, { newSince: '2026-12-22T10:01:30Z', sessions: [{ id: 's-ada', state: 'working', tools: [{ id: 'x', state: 'running', title: 'npm test', detail: { purpose: 'Run the list tests' } }] }] })
    expect(host.querySelectorAll('.group-presence .working-mark')).toHaveLength(1)
    expect([...host.querySelectorAll('.group-presence .working-words')].map((item) => item.textContent)).toEqual(['is working', 'is running the list tests'])
    expect(host.querySelector('.group-quote')?.textContent).toBe('You: @everyone ready?')
    expect([...host.querySelectorAll('.group-reply-head b')].map((item) => item.textContent), 'a second message close by needs no second name').toEqual(['Mira', 'Ada'])
    expect(host.querySelector('.group-divider.is-new')?.nextElementSibling?.getAttribute('data-message')).toBe('a1')
  })

  it('empties the field at once and gives the words back when the send fails', async () => {
    await mount(base)
    let refuse = (_: Error) => {}
    rpc.mockImplementation((method: string) => method === 'group.send' ? new Promise((_, reject) => { refuse = reject }) : Promise.resolve({}))
    const field = host.querySelector('textarea')!
    await act(async () => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field, '@Ada hello'); field.dispatchEvent(new Event('input', { bubbles: true })) })
    await act(async () => { host.querySelector<HTMLButtonElement>('.send-button')!.click() })
    expect(field.value).toBe('')
    await act(async () => { refuse(new Error('offline')); await Promise.resolve() })
    expect(field.value).toBe('@Ada hello')
    const key = (index: number) => (rpc.mock.calls.filter(([method]) => method === 'group.send')[index]![1] as { clientMessageId: string }).clientMessageId
    await act(async () => { host.querySelector<HTMLButtonElement>('.send-button')!.click() })
    expect(key(1), 'the same words again are the same message').toBe(key(0))
  })
})
