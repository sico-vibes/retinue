// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it } from 'vitest'
import { FailedNotice, failedNoticeParts } from './FailedNotice'

let host: HTMLDivElement, root: Root
afterEach(() => { act(() => root?.unmount()); host?.remove() })
const show = (node: React.ReactNode) => { if (!host?.isConnected) { host = document.createElement('div'); document.body.append(host); root = createRoot(host) } act(() => root.render(node)) }

describe('failed notice', () => {
  it('keeps the output out of the sentence and shows it on request', () => {
    const parts = failedNoticeParts('The setup script failed: npm ci exited with code 1.', { status: 'failed', detail: 'npm ci exited with code 1.' })!
    expect(parts.line).toBe('The setup script failed.')
    show(<FailedNotice {...parts} />)
    expect(host.querySelector('pre')).toBeNull()
    const link = host.querySelector('button')!
    expect(link.getAttribute('aria-label')).toBe('Show output')
    act(() => link.click())
    expect(host.querySelector('pre')?.textContent).toBe('npm ci exited with code 1.')
    expect(link.getAttribute('aria-expanded')).toBe('true')
  })

  it('leaves every other notice alone, and offers no output it does not have', () => {
    expect(failedNoticeParts('Running the setup script…', { status: 'running' })).toBeNull()
    expect(failedNoticeParts('Created Scout.', undefined)).toBeNull()
    expect(failedNoticeParts('It failed.', { status: 'failed' })).toEqual({ line: 'It failed.', output: null })
  })
})
