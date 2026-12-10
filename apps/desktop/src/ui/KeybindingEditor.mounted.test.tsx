// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { describe, expect, it, vi } from 'vitest'
import { KeybindingEditor } from './KeybindingEditor'

describe('the shortcut editor', () => {
  it('associates validation and save errors with the binding being edited', async () => {
    const host = document.createElement('div')
    document.body.append(host)
    const root = createRoot(host)
    const onSave = vi.fn(async () => 'That shortcut could not be saved. Try again.')
    try {
      await act(async () => root.render(<KeybindingEditor bindings={{}} disabled={false} onSave={onSave} />))
      const row = host.querySelector('[data-shortcut="conversation.new"]')!
      const change = row.querySelector<HTMLButtonElement>('.keybinding-keys')!
      const press = (key: string, extra: KeyboardEventInit) => act(async () => {
        change.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...extra }))
      })
      await act(async () => change.click())
      await press('k', { ctrlKey: true })
      const conflict = row.querySelector('[role="alert"]')!
      expect(conflict.textContent).toContain('Open the quick switcher')
      expect(change.getAttribute('aria-describedby')).toBe(conflict.id)
      expect(onSave).not.toHaveBeenCalled()

      await press('n', { ctrlKey: true, altKey: true })
      expect(onSave).toHaveBeenCalledWith({ 'conversation.new': 'Ctrl+Alt+N' })
      expect(row.querySelector('[role="alert"]')?.textContent).toContain('could not be saved')
    } finally {
      await act(async () => root.unmount())
      host.remove()
    }
  })
})
