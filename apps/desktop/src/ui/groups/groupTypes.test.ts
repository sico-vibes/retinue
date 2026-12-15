import { describe, expect, it } from 'vitest'
import { audienceFor, memberBusy, type GroupSummary } from './groupTypes'

const member = (agentId: string, name: string, extra: Record<string, unknown> = {}) => ({ agentId, name, archived: false, lead: false, addedAt: '', ...extra })
const group: GroupSummary = { id: 'g', name: 'Design', projectId: 'p', leadAgentId: 'mira', archived: false, createdAt: '', members: [member('mira', 'Mira'), member('ada', 'Ada'), member('wu', 'Wu'), member('old', 'Old', { archived: true })] }
const hired = [{ id: 'mira', name: 'Mira' }, { id: 'ada', name: 'Ada' }, { id: 'wu', name: 'Wu' }, { id: 'old', name: 'Old' }, { id: 'fifi', name: 'Fifi' }, { id: 'ada-b', name: 'Ada Bee' }]

describe('who a group message goes to', () => {
  it('goes to the lead when nobody is mentioned, and to nobody without a lead', () => {
    expect(audienceFor('What first?', group, hired)).toEqual({ kind: 'lead', ids: ['mira'] })
    expect(audienceFor('What first?', { ...group, leadAgentId: null }, hired).kind).toBe('nolead')
    expect(audienceFor('What first?', { ...group, leadAgentId: 'old' }, hired).kind).toBe('nolead')
  })
  it('wakes every member who is not archived on @everyone', () => {
    expect(audienceFor('@everyone, ideas?', group, hired)).toEqual({ kind: 'everyone', ids: ['mira', 'ada', 'wu'] })
  })
  it('wakes only named members, case-insensitively, and tells outsiders and unknown names apart', () => {
    expect(audienceFor('@ada and @WU please', group, hired)).toEqual({ kind: 'mention', ids: ['ada', 'wu'], outsiders: [], unknown: [] })
    expect(audienceFor('@Fifi @Nobody', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: ['fifi'], unknown: ['Nobody'] })
    // The longest name wins, so "Ada Bee" is not read as "Ada".
    expect(audienceFor('@Ada Bee look', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: ['ada-b'], unknown: [] })
  })
  it('never reads an email address as a mention', () => {
    expect(audienceFor('mail me at me@ada.dev', group, hired)).toEqual({ kind: 'lead', ids: ['mira'] })
  })
  it('counts a member busy while its conversation works or waits for a slot', () => {
    expect(memberBusy(member('a', 'A', { state: 'working' }))).toBe(true)
    expect(memberBusy(member('a', 'A', { state: 'queued' }))).toBe(true)
    expect(memberBusy(member('a', 'A', { state: 'idle' }))).toBe(false)
  })
})
