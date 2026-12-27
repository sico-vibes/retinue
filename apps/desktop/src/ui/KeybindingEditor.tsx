// Phase 1: Settings › Keyboard. Press a new shortcut for an
// action; the daemon keeps only what differs from the defaults.
import { useId, useState, type ReactNode } from 'react'
import { AlertTriangle, RotateCcw } from 'lucide-react'
import { Keys } from './Keys'
import { Button } from './parts'
import { SettingsGroup } from './SettingsParts'
import { keysFor, normalizeBindings, shortcutConflict, shortcutFromEvent, shortcutProblem, SHORTCUT_ACTIONS, type ShortcutActionId, type ShortcutBindings } from './shortcuts'

export function KeybindingEditor({ first, bindings, disabled = false, onSave }: {
  first?: ReactNode
  bindings: ShortcutBindings
  disabled?: boolean
  /** Stores the new overrides; resolves to an error sentence on failure. */
  onSave: (next: ShortcutBindings) => Promise<string | null | undefined | void>
}) {
  const [recording, setRecording] = useState<ShortcutActionId | null>(null)
  const [problem, setProblem] = useState<{ action: ShortcutActionId; message: string; taken?: { by: ShortcutActionId; keys: string } } | null>(null)
  const problemId = useId()
  const save = async (action: ShortcutActionId, next: ShortcutBindings) => {
    const failure = await onSave(normalizeBindings(next))
    if (failure) setProblem({ action, message: failure })
  }
  const withValue = (id: ShortcutActionId, keys: string | null): ShortcutBindings => {
    const next = { ...bindings }
    const fallback = SHORTCUT_ACTIONS.find((action) => action.id === id)?.keys ?? null
    if (keys === fallback) delete next[id]; else next[id] = keys
    return next
  }
  const onKey = (id: ShortcutActionId, event: React.KeyboardEvent<HTMLButtonElement>) => {
    if (recording !== id) return
    if (event.key === 'Tab') { setRecording(null); return }
    event.preventDefault()
    event.stopPropagation()
    if (event.key === 'Escape') { setRecording(null); setProblem(null); return }
    // Backspace or Delete, alone, clears the shortcut.
    if ((event.key === 'Backspace' || event.key === 'Delete') && !event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey) { setProblem(null); setRecording(null); void save(id, withValue(id, null)); return }
    const keys = shortcutFromEvent(event.nativeEvent)
    if (!keys) return
    const refused = shortcutProblem(keys)
    if (refused) { setProblem({ action: id, message: refused }); return }
    const other = shortcutConflict(id, keys, bindings)
    if (other) { setProblem({ action: id, message: `${keys} is already used for “${other.label}”.`, taken: { by: other.id, keys } }); return }
    setProblem(null)
    setRecording(null)
    void save(id, withValue(id, keys))
  }
  /** Give the keys to this action and take them from the one that had them, in one save. */
  const replace = (id: ShortcutActionId, taken: { by: ShortcutActionId; keys: string }) => {
    setProblem(null); setRecording(null)
    void save(id, { ...withValue(id, taken.keys), [taken.by]: null })
  }
  return <SettingsGroup title="Keyboard shortcuts">
    {first}
    <ul className="keybinding-list" data-setting="shortcuts.bindings">
      {SHORTCUT_ACTIONS.map((action) => {
        const keys = keysFor(action.id, bindings)
        const changed = action.id in bindings
        const active = recording === action.id
        const issue = problem?.action === action.id ? problem : undefined
        const label = active ? `Press a new shortcut for ${action.label}. Backspace clears it, Esc cancels.` : keys ? `Change the shortcut for ${action.label}: ${keys}` : `Change the shortcut for ${action.label}`
        return <li key={action.id} data-shortcut={action.id}>
          <span className="keybinding-label">{action.label}</span>
          <button type="button" className={`keybinding-keys${active ? ' recording' : ''}`} disabled={disabled} aria-label={label} aria-describedby={issue ? problemId : undefined} onClick={() => { setProblem(null); setRecording(active ? null : action.id) }} onBlur={(event) => { if (active && !(event.relatedTarget as HTMLElement | null)?.closest('.keybinding-problem')) setRecording(null) }} onKeyDown={(event) => onKey(action.id, event)}>
            {active ? 'Press keys, or Backspace to clear' : keys ? <Keys keys={keys} /> : 'Add shortcut'}
          </button>
          <span className="keybinding-actions">
            {changed && <button type="button" className="composer-icon-button" disabled={disabled} aria-label={`Reset the shortcut for ${action.label}`} title="Reset" onClick={() => { const next = { ...bindings }; delete next[action.id]; setProblem(null); void save(action.id, next) }}><RotateCcw size={14} aria-hidden="true" /></button>}
          </span>
          {issue && <div className="keybinding-problem"><AlertTriangle size={14} aria-hidden="true" /><p id={problemId} role="alert">{issue.message}</p>{issue.taken && <Button size="s" onClick={() => replace(action.id, issue.taken!)}>Replace</Button>}</div>}
        </li>
      })}
    </ul>
  </SettingsGroup>
}
