// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

vi.mock('../tauri', () => ({ rpc: async () => ({ agents: [
  { id: 'a1', name: 'Ada', role: 'Backend engineer', color: 'blue', runtimeId: 'rt-codex', archived: true },
  // Its coding agent is gone and it never had a role: a name and a face, no empty line.
  { id: 'a2', name: 'Bo', color: 'mint', runtimeId: 'rt-gone', archived: true },
  { id: 'a3', name: 'Cy', color: 'mint', runtimeId: 'rt-codex' },
] }) }))
const { ArchivedBots } = await import('./ArchivedBots')

it('shows who each archived employee was: face, role and coding agent', async () => {
  const host = document.body.appendChild(document.createElement('div'))
  const root = createRoot(host)
  await act(async () => { root.render(<ArchivedBots runtimes={[{ id: 'rt-codex', provider: 'codex' }] as never} onClose={() => undefined} onRestore={async () => undefined} onDelete={() => undefined} />) })
  const rows = [...host.querySelectorAll('.archived-bot-row')]
  expect(rows.map((row) => row.querySelector('.archived-bot-copy')?.textContent)).toEqual(['AdaBackend engineer · Codex', 'Bo'])
  expect(rows.every((row) => row.querySelector('.profile-photo-mark.is-resting'))).toBe(true)
  expect(rows[1].querySelector('small')).toBeNull()
  act(() => root.unmount()); host.remove()
})
