import { describe, expect, it } from 'vitest'
import { CHAT_STICK_THRESHOLD, earlierWindow, followsBottom, type ScrollSource } from './chatScroll'

const element = (scrollTop: number, scrollHeight: number, clientHeight: number): ScrollSource => ({ scrollTop, scrollHeight, clientHeight })

describe('followsBottom', () => {
  it('stops at the smallest scroll up and stays stopped while the reply grows', () => {
    expect(followsBottom(true, 400, element(380, 500, 100))).toBe(false)
    expect(followsBottom(false, 380, element(380, 520, 100))).toBe(false)
  })

  it('starts again on the way back down, inside the threshold only', () => {
    expect(followsBottom(false, 340, element(400 - CHAT_STICK_THRESHOLD, 500, 100))).toBe(true)
    expect(followsBottom(false, 340, element(400 - CHAT_STICK_THRESHOLD - 1, 500, 100))).toBe(false)
  })

  it('is not fooled by content that shrinks, or by a reading that did not move', () => {
    expect(followsBottom(true, 900, element(400, 500, 100))).toBe(true)
    expect(followsBottom(true, 380, element(380, 500, 100))).toBe(true)
  })

  it('keeps following while it glides down to a message just sent, unless the reader scrolls up', () => {
    expect(followsBottom(true, 100, element(180, 900, 100), true)).toBe(true)
    expect(followsBottom(true, 180, element(150, 900, 100), true)).toBe(false)
    expect(followsBottom(false, 150, element(160, 900, 100), true)).toBe(false)
  })
})

describe('earlierWindow', () => {
  it('shows the requested count, offers more until the top, and caps at the total', () => {
    expect(earlierWindow(8, 20)).toEqual({ shown: 8, canLoad: true, next: 16 })
    expect(earlierWindow(16, 20)).toEqual({ shown: 16, canLoad: true, next: 20 })
    expect(earlierWindow(20, 20)).toEqual({ shown: 20, canLoad: false, next: 20 })
    expect(earlierWindow(8, 8)).toEqual({ shown: 8, canLoad: false, next: 8 })
    expect(earlierWindow(8, 3)).toEqual({ shown: 3, canLoad: false, next: 3 })
    expect(earlierWindow(0, 3)).toEqual({ shown: 0, canLoad: true, next: 3 })
  })
})
