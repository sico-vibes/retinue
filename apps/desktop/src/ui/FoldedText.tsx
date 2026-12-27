// A long message the owner pasted is folded, so the replies around it stay in reach.
import { useState, type ReactNode } from 'react'
import './foldedText.css'

const LINES = 24
const CHARS = 2400

export function isLongMessage(text: string): boolean {
  return text.length > CHARS || text.split('\n', LINES + 1).length > LINES
}

export function FoldedText({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState(false)
  return <>
    <div className={`folded-text${open ? ' is-open' : ''}`}>{children}</div>
    <button type="button" className="link-btn folded-text-toggle" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? 'Show less' : 'Show the whole message'}</button>
  </>
}
