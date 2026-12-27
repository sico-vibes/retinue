import { describe, expect, it } from 'vitest'
import { paintVerdict } from './paintCheck'

/** A square frame drawn by `at(x, y)`, as readPixels returns it. */
const frame = (size: number, at: (x: number, y: number) => [number, number, number, number]) => Uint8Array.from(Array.from({ length: size * size }, (_, index) => at(index % size, Math.floor(index / size))).flat())
const inside = (x: number, y: number) => x > 4 && x < 15 && y > 4 && y < 15

describe('paintVerdict', () => {
  it('sees metal: clear corners and many greys', () => {
    expect(paintVerdict(frame(20, (x, y) => inside(x, y) ? [40 + x * 10, 40 + x * 10, 50 + x * 10, 255] : [0, 0, 0, 0]))).toBe('metal')
  })
  it('sees the white square that software WebGL draws', () => {
    expect(paintVerdict(frame(20, () => [255, 255, 255, 255]))).toBe('flat')
    // A full square is not the mark even when its grey moves a little.
    expect(paintVerdict(frame(20, (x) => [200 + x, 200 + x, 200 + x, 255]))).toBe('flat')
  })
  it('sees a mark filled with one colour', () => {
    expect(paintVerdict(frame(20, (x, y) => inside(x, y) ? [255, 255, 255, 255] : [0, 0, 0, 0]))).toBe('flat')
  })
  it('waits while nothing, or almost nothing, is drawn yet', () => {
    expect(paintVerdict(frame(20, () => [0, 0, 0, 0]))).toBe('blank')
    expect(paintVerdict(frame(20, (x, y) => x === 9 && y === 9 ? [255, 255, 255, 255] : [0, 0, 0, 0]))).toBe('blank')
    expect(paintVerdict(new Uint8Array())).toBe('blank')
  })
})
