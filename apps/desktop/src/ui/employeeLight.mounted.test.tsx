// @vitest-environment happy-dom
// Portrait's light comes from the photo on screen (25 December 2026): nothing until it is read, never another employee's,
// and the chosen colour when there is no photo or it cannot be read.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { PROFILE_PHOTOS } from '../blob/photos'
import type { Agent } from '../types'
import { employeeLight, useEmployeeLight } from './employeeLight'

const person = (id: string, photo?: string) => ({ id, name: id, color: '#E8C15A', look: photo ? { photo } : null }) as unknown as Agent
let host: HTMLDivElement
let root: Root
let reads: Array<{ src: string; done: (ok: boolean) => void }>
let ground: [number, number, number]
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  reads = []; ground = [40, 70, 150]
  vi.stubGlobal('Image', class { src = ''; decode() { return new Promise<void>((resolve, reject) => { reads.push({ src: this.src, done: (ok) => ok ? resolve() : reject(new Error('unreadable')) }) }) } })
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation((() => ({ drawImage: () => undefined, getImageData: () => ({ width: 48, height: 48, data: new Uint8ClampedArray(48 * 48 * 4).map((_, index) => [...ground, 255][index % 4]!) }) })) as never)
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
})
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); vi.restoreAllMocks() })

function Probe({ agent, wanted }: { agent: Agent | null; wanted: boolean }) { return <i>{useEmployeeLight(agent, wanted)?.['--who'] ?? 'plain'}</i> }
const show = (agent: Agent | null, wanted = true) => act(async () => { root.render(<Probe agent={agent} wanted={wanted} />) })
const answer = (index: number, ok = true) => act(async () => { reads[index]!.done(ok); await Promise.resolve() })
const chosen = employeeLight('#E8C15A')['--who']

describe('employee light', () => {
  it('uses the chosen colour without a photo, and nothing when the theme does not ask', async () => {
    await show(person('a')); expect(host.textContent).toBe(chosen)
    await show(person('a'), false); expect(host.textContent).toBe('plain')
    await show(null); expect(host.textContent).toBe('plain')
    expect(reads).toHaveLength(0)
  })

  it('stays plain until the photo is read, then remembers it', async () => {
    const agent = person('b', PROFILE_PHOTOS[0]!.id)
    await show(agent); expect(host.textContent).toBe('plain')
    await answer(0); expect(host.textContent).toMatch(/^#[0-9a-f]{6}$/); expect(host.textContent).not.toBe(chosen)
    const blue = host.textContent
    await show(person('a')); await show(agent)
    expect(host.textContent).toBe(blue); expect(reads).toHaveLength(1)
  })

  it('never lights one employee with the photo of another', async () => {
    await show(person('c', PROFILE_PHOTOS[1]!.id)); await show(person('d', PROFILE_PHOTOS[2]!.id))
    await answer(0); expect(host.textContent).toBe('plain')
    ground = [180, 60, 40]; await answer(1)
    expect(host.textContent).toMatch(/^#/)
  })

  it('falls back to the chosen colour when a photo cannot be read', async () => {
    await show(person('e', PROFILE_PHOTOS[3]!.id)); await answer(0, false)
    expect(host.textContent).toBe(chosen)
  })
})
