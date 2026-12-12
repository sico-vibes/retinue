// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from 'vitest'
import { querySystemFonts } from './systemFonts'

function stubFonts(value: unknown) {
  Object.defineProperty(window, 'queryLocalFonts', { configurable: true, value })
}

afterEach(() => {
  Reflect.deleteProperty(window, 'queryLocalFonts')
})

describe('installed fonts', () => {
  it('reads families from the Local Font Access API and deduplicates them', async () => {
    stubFonts(async () => [{ family: 'Segoe UI' }, { family: 'Segoe UI' }, { family: 'Wingdings' }])
    expect(await querySystemFonts()).toEqual({ status: 'ready', families: ['Segoe UI', 'Wingdings'] })
  })

  it('falls back when the API is missing', async () => {
    expect(await querySystemFonts()).toEqual({ status: 'unavailable', families: [] })
  })

  it('falls back when permission is denied', async () => {
    stubFonts(async () => { throw new DOMException('The request is not allowed by the user agent.', 'NotAllowedError') })
    expect(await querySystemFonts()).toEqual({ status: 'unavailable', families: [] })
  })
})
