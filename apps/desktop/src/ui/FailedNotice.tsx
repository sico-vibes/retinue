// Something Retinue tried in this conversation did not work (A-32). Ordinary notices stay grey; this one
// says it in ink with a red mark, and keeps what the tool printed behind "Show output".
import { useState } from 'react'
import { Terminal } from 'lucide-react'
import { ProblemLine } from './ProblemLine'

/** The sentence, and the output it was built from when the notice carries one. */
export function failedNoticeParts(text: string, meta: unknown): { line: string; output: string | null } | null {
  const value = meta && typeof meta === 'object' ? meta as { status?: unknown; detail?: unknown } : {}
  if (value.status !== 'failed') return null
  const output = typeof value.detail === 'string' && value.detail.trim() ? value.detail.trim() : null
  const at = output ? text.indexOf(`: ${output}`) : -1
  return { line: at > 0 ? `${text.slice(0, at)}.` : text, output }
}

export function FailedNotice({ id, line, output }: { id?: string; line: string; output: string | null }) {
  const [open, setOpen] = useState(false)
  return <ProblemLine id={id} className="failure-line" text={line} actions={output ? [{ key: 'output', label: open ? 'Hide output' : 'Show output', icon: Terminal, expanded: open, onClick: () => setOpen(!open) }] : []}>
    {output && open && <pre>{output}</pre>}
  </ProblemLine>
}
