import { describe, expect, it } from 'vitest'
import { MAX_PINNED_TABS, POLISH_MAX_TABS, openTab } from './ProfessionalTabs'

const ten = Array.from({ length: 10 }, (_, index) => `s${index}`)

describe('the Professional tab strip keeps at most 10 tabs', () => {
  it('opening an eleventh closes the oldest tab', () => {
    expect(openTab(ten, 'new', [], POLISH_MAX_TABS)).toEqual([...ten.slice(1), 'new'])
  })
  it('a pinned tab counts toward the 10 but is never the one closed', () => {
    expect(openTab(ten, 'new', ['s0', 's1'], POLISH_MAX_TABS)).toEqual(['s0', 's1', ...ten.slice(3), 'new'])
  })
  it('re-opening a tab that is already open changes nothing', () => {
    expect(openTab(ten, 's4', [], POLISH_MAX_TABS)).toEqual(ten)
  })
  it('leaves one place free, because at most 9 tabs can be pinned', () => {
    expect(MAX_PINNED_TABS).toBe(9)
    const pinned = ten.slice(0, 9)
    expect(openTab(ten, 'new', pinned, POLISH_MAX_TABS)).toEqual([...pinned, 'new'])
  })
})
