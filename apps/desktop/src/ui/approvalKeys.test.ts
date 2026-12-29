// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from 'vitest'
import { APPROVAL_KEY_GUARD_MS, approvalChoices, composerApprovalChoice, isStrayApprovalKey, isWriting } from './approvalKeys'

afterEach(() => { document.body.innerHTML = '' })
const key = (value: string, more = {}) => ({ key: value, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, repeat: false, ...more })
const permission = { id: 'p', choices: ['allow_for_session', 'allow_once', 'deny'] }
const ready = { empty: true, shownForMs: APPROVAL_KEY_GUARD_MS }

describe('approval keys', () => {
  it('knows when the owner is writing', () => {
    document.body.innerHTML = '<textarea></textarea><input type="search"><input type="checkbox"><button></button>'
    const [box, search, tick, button] = Array.from(document.body.children) as HTMLElement[]
    expect([box, search, tick, button].map((node) => isWriting(node!))).toEqual([true, true, false, false])
    expect(isWriting(document.body)).toBe(false)
  })
  it('ignores Enter and Space that were already on their way, and a held key', () => {
    expect(isStrayApprovalKey(key('Enter'), 100)).toBe(true)
    expect(isStrayApprovalKey(key(' '), 100)).toBe(true)
    expect(isStrayApprovalKey(key('Enter', { repeat: true }), 5000)).toBe(true)
    expect(isStrayApprovalKey(key('Enter'), APPROVAL_KEY_GUARD_MS)).toBe(false)
    expect(isStrayApprovalKey(key('Escape'), 0)).toBe(false)
  })
  it('takes the narrowest yes', () => {
    expect(approvalChoices(permission.choices)).toEqual({ allow: 'allow_once', deny: 'deny' })
    expect(approvalChoices(['AllowOnce', 'RejectOnce'])).toEqual({ allow: 'AllowOnce', deny: 'RejectOnce' })
    expect(approvalChoices(undefined)).toEqual({ allow: null, deny: null })
  })
  it('answers from an empty message box only', () => {
    expect(composerApprovalChoice(key('Enter', { ctrlKey: true }), permission, ready)).toBe('allow_once')
    expect(composerApprovalChoice(key('Backspace', { ctrlKey: true }), permission, ready)).toBe('deny')
    expect(composerApprovalChoice(key('Enter'), permission, ready)).toBeNull()
    expect(composerApprovalChoice(key('Enter', { ctrlKey: true }), permission, { ...ready, empty: false })).toBeNull()
    expect(composerApprovalChoice(key('Backspace', { ctrlKey: true }), permission, { ...ready, empty: false })).toBeNull()
    expect(composerApprovalChoice(key('Enter', { ctrlKey: true }), permission, { ...ready, shownForMs: 100 })).toBeNull()
    // The request opened its own conversation: the owner needs a moment to see whose it is (25 December 2026).
    expect(composerApprovalChoice(key('Enter', { ctrlKey: true }), permission, { empty: true, shownForMs: 900, moved: true })).toBeNull()
    expect(composerApprovalChoice(key('Enter', { ctrlKey: true }), permission, { empty: true, shownForMs: 1600, moved: true })).toBe('allow_once')
    expect(composerApprovalChoice(key('Enter', { ctrlKey: true, repeat: true }), permission, ready)).toBeNull()
    expect(composerApprovalChoice(key('Enter', { ctrlKey: true }), { ...permission, kind: 'proposal' }, ready)).toBeNull()
    expect(composerApprovalChoice(key('Enter', { ctrlKey: true }), null, ready)).toBeNull()
  })
})
