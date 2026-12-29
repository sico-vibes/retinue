import { describe, expect, it } from 'vitest'
import { audienceFor, doingAfterName, memberBusy, presenceOf, reactionPills, receiptLine, retryText, type GroupMember, type GroupMessage, type GroupSummary } from './groupTypes'

const member = (agentId: string, name: string, extra: Partial<GroupMember> = {}): GroupMember => ({ agentId, name, archived: false, lead: false, addedAt: '', ...extra })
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

const withMembers = (members: GroupMember[], extras: { id: string; name: string }[] = []): { group: GroupSummary; hired: { id: string; name: string }[] } => ({
  group: { ...group, members },
  hired: [...members.filter((item) => !item.archived).map((item) => ({ id: item.agentId, name: item.name })), ...extras],
})

describe('audienceFor edge cases agree with the daemon mention parser', () => {
  it('matches case-insensitively at punctuation boundaries and ignores underscores inside tokens', () => {
    expect(audienceFor('@ADA, @Wu: hi!', group, hired)).toEqual({ kind: 'mention', ids: ['ada', 'wu'], outsiders: [], unknown: [] })
    expect(audienceFor('(@Ada) and @Wu.', group, hired)).toEqual({ kind: 'mention', ids: ['ada', 'wu'], outsiders: [], unknown: [] })
    expect(audienceFor('@Ada-', group, hired)).toEqual({ kind: 'mention', ids: ['ada'], outsiders: [], unknown: [] })
    expect(audienceFor('@Ada_x', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['Ada_x'] })
    expect(audienceFor('@AdaBee', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['AdaBee'] })
  })
  it('takes the longest member name first and never matches a prefix of another token', () => {
    const { group: annGroup, hired: annHired } = withMembers([member('mira', 'Mira'), member('ann', 'Ann'), member('anna', 'Anna')])
    const both = audienceFor('@Ann, @Anna!', annGroup, annHired)
    expect(both.kind).toBe('mention')
    expect(both.ids.slice().sort()).toEqual(['ann', 'anna'])
    expect(audienceFor('@Annabelle', annGroup, annHired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['Annabelle'] })
    const { group: adaGroup, hired: adaHired } = withMembers([member('mira', 'Mira'), member('ada', 'Ada'), member('ada-l', 'Ada Lovelace')])
    expect(audienceFor('@Ada Lovelace look', adaGroup, adaHired)).toEqual({ kind: 'mention', ids: ['ada-l'], outsiders: [], unknown: [] })
  })
  it('matches unicode member names case-insensitively and reads ordinary emails as text', () => {
    const { group: unicodeGroup, hired: unicodeHired } = withMembers([member('mira', 'Mira'), member('zoe', 'Zoë'), member('jose', 'José')])
    expect(audienceFor('@zoë hi', unicodeGroup, unicodeHired)).toEqual({ kind: 'mention', ids: ['zoe'], outsiders: [], unknown: [] })
    expect(audienceFor('@José hi', unicodeGroup, unicodeHired)).toEqual({ kind: 'mention', ids: ['jose'], outsiders: [], unknown: [] })
    expect(audienceFor('mail me at user.name@ada.dev and user+tag@ada.dev', group, hired)).toEqual({ kind: 'lead', ids: ['mira'] })
  })
  it('reads @everyone with names as everyone once, and underscores after it as an unknown token', () => {
    expect(audienceFor('@everyone @Ada', group, hired)).toEqual({ kind: 'everyone', ids: ['mira', 'ada', 'wu'] })
    expect(audienceFor('@everyone.', group, hired)).toEqual({ kind: 'everyone', ids: ['mira', 'ada', 'wu'] })
    expect(audienceFor('@everyone_', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['everyone_'] })
  })

  // Inputs on which the window and `groups::parse_mentions` (crates/retinue-daemon/src/groups.rs) once disagreed;
  // the exact list is in docs/research/groups-2026-12-14/edge-cases.md.
  it('ignores an @ right after + % or -, as the daemon does', () => {
    expect(audienceFor('me+@Ada', group, hired)).toEqual({ kind: 'lead', ids: ['mira'] })
    expect(audienceFor('me%@Ada', group, hired)).toEqual({ kind: 'lead', ids: ['mira'] })
    expect(audienceFor('me-@Ada', group, hired)).toEqual({ kind: 'lead', ids: ['mira'] })
    expect(audienceFor('user+@Ada.com', group, hired)).toEqual({ kind: 'lead', ids: ['mira'] })
  })
  it('lets unicode letters bound @everyone and names, as the daemon does', () => {
    expect(audienceFor('@everyoneé', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['everyoneé'] })
    expect(audienceFor('é@everyone', group, hired)).toEqual({ kind: 'lead', ids: ['mira'] })
    const { group: zoeGroup, hired: zoeHired } = withMembers([member('mira', 'Mira'), member('zoe', 'Zoë')])
    expect(audienceFor('@Zoëé', zoeGroup, zoeHired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['Zoëé'] })
    expect(audienceFor('é@Zoë', zoeGroup, zoeHired)).toEqual({ kind: 'lead', ids: ['mira'] })
  })
  it('keeps an unknown unicode name whole', () => {
    const { group: strangerGroup, hired: strangerHired } = withMembers([member('mira', 'Mira')])
    expect(audienceFor('@José hi', strangerGroup, strangerHired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['José'] })
  })
  it('reads numeric, hyphen and underscore-start tokens as unknown names', () => {
    expect(audienceFor('@123', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['123'] })
    expect(audienceFor('@-x', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['-x'] })
    expect(audienceFor('@_everyone', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['_everyone'] })
  })
  it('lists an unknown name once whatever its case', () => {
    expect(audienceFor('@Nobody @nobody', group, hired)).toEqual({ kind: 'mention', ids: [], outsiders: [], unknown: ['Nobody'] })
  })
  it('never lets a matched name eat a longer token beside it', () => {
    expect(audienceFor('@Ada @AdaX', group, hired)).toEqual({ kind: 'mention', ids: ['ada'], outsiders: [], unknown: ['AdaX'] })
  })
  it('keeps the outsiders and unknown names next to @everyone, so the chip can name them', () => {
    expect(audienceFor('@everyone @Fifi @Nobody', group, hired)).toEqual({ kind: 'everyone', ids: ['mira', 'ada', 'wu'], outsiders: ['fifi'], unknown: ['Nobody'] })
  })
  it('gives a tie between names of the same length to the member, as the daemon does', () => {
    const { group: tieGroup } = withMembers([member('mira', 'Mira'), member('ada', 'Ada')])
    expect(audienceFor('@ada hi', tieGroup, [{ id: 'ada-2', name: 'ADA' }, { id: 'mira', name: 'Mira' }, { id: 'ada', name: 'Ada' }])).toEqual({ kind: 'mention', ids: ['ada'], outsiders: [], unknown: [] })
  })
})

describe('a failed member turn', () => {
  const at = (seq: number, authorKind: GroupMessage['authorKind'], text: string, extra: Partial<GroupMessage> = {}): GroupMessage => ({ seq, id: `m${seq}`, groupId: 'g', authorKind, text, createdAt: '', ...extra })
  const { group: live, hired: people } = withMembers([member('mira', 'Mira', { conversationId: 's-mira' }), member('ada', 'Ada', { conversationId: 's-ada' }), member('wu', 'Wu')])
  const failure = at(9, 'system', "Ada's turn failed: no.", { memberSessionId: 's-ada' })
  it('asks only that member again, and keeps other names without waking them', () => {
    expect(retryText(failure, [at(1, 'owner', '@everyone check the copy with @Wu'), failure], live, people)).toBe('@Ada check the copy with Wu')
    expect(audienceFor(retryText(failure, [at(1, 'owner', '@Wu @Ada: go'), failure], live, people)!, live, people)).toMatchObject({ kind: 'mention', ids: ['ada'] })
  })
  it('offers nothing when the owner did not ask, or the message is not loaded', () => {
    expect(retryText(failure, [at(1, 'owner', '@Ada first'), at(2, 'agent', '@Ada please look', { agentId: 'mira' }), failure], live, people)).toBeNull()
    expect(retryText(failure, [failure], live, people)).toBeNull()
    expect(retryText({ ...failure, memberSessionId: null }, [at(1, 'owner', '@Ada go'), failure], live, people)).toBeNull()
  })
})

describe('who is working in a group', () => {
  it('names each busy member and says who is next', () => {
    const say = (states: string[]) => presenceOf(states.map((state, index) => member(`m${index}`, `M${index}`, { state }))).map((item) => `${item.member.name} ${item.text}`)
    expect(say(['queued', 'working', 'idle', 'queued', 'waiting_permission'])).toEqual(['M1 is working', 'M4 needs you', 'M0 is next', 'M3 is waiting'])
  })
  it('shows a member held by its usage limit only while the group waits for it', () => {
    const held = [member('a', 'Ada', { state: 'limited' })]
    expect(presenceOf(held)).toEqual([])
    expect(presenceOf(held, new Set(['a'])).map((item) => item.text)).toEqual(['is waiting for its usage limit'])
  })

  it('reads as a sentence after the name', () => {
    expect(['Running npm test', 'Ada is working', 'Three files left'].map((label) => doingAfterName(label, 'Ada'))).toEqual(['is running npm test', 'is working', 'is working: Three files left'])
  })
})

describe('what is said under a message', () => {
  const names: Record<string, string> = { a: 'Ada', b: 'Grey', c: 'Mira' }
  const receipt = (agentId: string, state: 'queued' | 'working' | 'passed' | 'stopped' | 'failed') => ({ messageId: 'm', agentId, state, seenAt: state === 'queued' ? null : 'x' })
  const line = (...receipts: ReturnType<typeof receipt>[]) => receiptLine({ receipts }, (id) => names[id]!)

  it('says who has seen it and who will not answer, and leaves a failure to its own notice', () => {
    expect(line()).toEqual({ open: false, seen: '', notes: [] })
    expect(line(receipt('a', 'queued'))).toEqual({ open: true, seen: 'Not seen yet', notes: [] })
    expect(line(receipt('a', 'working'), receipt('b', 'queued')).seen).toBe('Seen by 1 of 2')
    expect(line(receipt('a', 'passed'), receipt('b', 'passed'), receipt('c', 'stopped'))).toEqual({ open: false, seen: 'Seen by everyone asked', notes: ['Ada and Grey had nothing to add', 'Mira was stopped'] })
    expect(line(receipt('a', 'failed')).notes).toEqual([])
  })

  it('gathers the same reaction into one pill, yours first', () => {
    const agent = (agentId: string, emoji: string) => ({ authorKind: 'agent' as const, agentId, emoji })
    expect(reactionPills([agent('a', '👍'), agent('b', '🎉'), { authorKind: 'owner', emoji: '👍' }], (id) => names[id]!)).toEqual([{ emoji: '👍', mine: true, names: ['You', 'Ada'] }, { emoji: '🎉', mine: false, names: ['Grey'] }])
  })
})
