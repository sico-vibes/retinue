import { describe, expect, it } from 'vitest'
import { describeRun, noticeRuns } from './noticeGroups'

const user = (id: string, kind = '') => ({ kind: 'message', id, value: { role: 'user', content: 'x', meta: kind ? { kind } : {} } })
const reply = (id: string) => ({ kind: 'message', id, value: { role: 'assistant', content: 'done' } })
const note = (id: string, kind = 'auto_retry') => ({ kind: 'message', id, value: { role: 'notice', content: 'n', meta: { kind } } })
const error = (id: string) => ({ kind: 'activity', id, activityKind: 'turn', activity: { state: 'failed' } })

describe('noticeRuns', () => {
  it('leaves one status note alone', () => {
    const runs = noticeRuns([user('u'), note('n1'), reply('r')])
    expect(runs.byStart.size).toBe(0)
  })

  it('folds two or more status items in a row into one run', () => {
    const runs = noticeRuns([user('u'), note('n1'), note('n2', 'context_reset'), user('c', 'auto_retry'), reply('r')])
    expect([...runs.byStart.keys()]).toEqual(['n1'])
    expect(runs.byStart.get('n1')!.ids).toEqual(['n1', 'n2', 'c'])
    expect(describeRun(runs.byStart.get('n1')!)).toBe('3 status updates')
  })

  it('folds a lone error the agent recovered from, and keeps an open one', () => {
    const recovered = noticeRuns([user('u'), error('e1'), reply('r')])
    expect(recovered.member.has('e1')).toBe(true)
    expect(recovered.recovered.has('e1')).toBe(true)
    expect(describeRun(recovered.byStart.get('e1')!)).toBe('1 error, recovered')
    const open = noticeRuns([user('u'), reply('r'), error('e2')])
    expect(open.member.has('e2')).toBe(false)
  })

  it('never folds content notices, and a kept item breaks the run', () => {
    const content = noticeRuns([note('d1', 'delegation'), note('d2', 'pull_request')])
    expect(content.byStart.size).toBe(0)
    const kept = noticeRuns([note('n1'), note('n2'), error('e')], 0, new Set(['e']))
    expect(kept.byStart.get('n1')!.ids).toEqual(['n1', 'n2'])
    expect(kept.member.has('e')).toBe(false)
    const recovered = noticeRuns([note('n1'), error('e'), reply('r')], 0, new Set(['e']))
    expect(recovered.byStart.get('n1')!.ids).toEqual(['n1', 'e'])
  })

  it('counts a teammate relay as no reply', () => {
    const runs = noticeRuns([error('e'), { kind: 'message', id: 'b', value: { role: 'assistant', content: 'x', meta: { kind: 'blob_reply' } } }])
    expect(runs.member.has('e')).toBe(false)
  })

  it('starts at the first shown row', () => {
    const runs = noticeRuns([note('a'), note('b'), note('c')], 1)
    expect(runs.byStart.get('b')!.ids).toEqual(['b', 'c'])
  })
})
