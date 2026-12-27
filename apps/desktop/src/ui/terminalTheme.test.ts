// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest'

vi.mock('@xterm/xterm', () => ({ Terminal: class {} }))
vi.mock('@xterm/addon-fit', () => ({ FitAddon: class {} }))
import { themeFor } from './TerminalView'

afterEach(() => { document.body.innerHTML = '' })

it('draws red, green and amber in the look\'s own colours, and only when they are plain colours', () => {
  const host = document.createElement('div'); document.body.append(host)
  host.style.setProperty('--text-1', '#f3f3f2')
  const plain = themeFor(host)
  host.style.setProperty('--status-danger', '#e5484d')
  host.style.setProperty('--status-success', '#30a46c')
  host.style.setProperty('--status-working', 'color-mix(in srgb, red, blue)')
  const own = themeFor(host)
  expect(own).toMatchObject({ foreground: '#f3f3f2', red: '#e5484d', green: '#30a46c' })
  // xterm cannot read a mixed colour: the built-in amber stays.
  expect(own.yellow).toBe(plain.yellow)
})
