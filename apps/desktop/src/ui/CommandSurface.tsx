// One place to look for anything (A-35): Ctrl+K opens it, and "Go to", "Messages" and "Files" are tabs of
// the same window. Each tab keeps its own dialog; they share this frame, these tabs and this key row.
import type { ReactNode } from 'react'
import { Segments } from './parts'

export type CommandPlace = 'go' | 'messages' | 'files'
export interface CommandTabsProps { places: readonly CommandPlace[]; onPlace: (place: CommandPlace, query: string) => void }
const LABEL: Record<CommandPlace, string> = { go: 'Go to', messages: 'Messages', files: 'Files' }

/** The tabs under the search field. Moving to another keeps what was typed. */
export function CommandTabs({ at, query, tabs }: { at: CommandPlace; query: string; tabs?: CommandTabsProps }) {
  if (!tabs || tabs.places.length < 2) return null
  return <div className="command-tabs"><Segments as="tabs" label="Search in" value={at} options={tabs.places.map((value) => ({ value, label: LABEL[value] }))} onChange={(place) => { if (place !== at) tabs.onPlace(place, query) }} /></div>
}

export function CommandKeys({ open = 'Open', children }: { open?: string; children?: ReactNode }) {
  return <footer className="quick-switcher-hint">{children && <span className="command-note" role="status">{children}</span>}<span className="command-keys"><kbd>↑↓</kbd> Move</span><span><kbd>↵</kbd> {open}</span><span><kbd>Esc</kbd> Close</span></footer>
}
