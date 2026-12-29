// Something Retinue tried in this conversation did not work (A-32). Ordinary notices stay grey; this one
// says it in ink with a red mark, and keeps what the tool printed behind "Show output".
import { useId, useState } from 'react'
import { AlertCircle } from 'lucide-react'
import './failedNotice.css'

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
  const outputId = useId()
  return <div id={id} className="failed-notice">
    <p><AlertCircle size={14} aria-hidden="true" /><span>{line}</span>{output && <button type="button" className="failed-notice-link" aria-expanded={open} aria-controls={outputId} onClick={() => setOpen(!open)}>{open ? 'Hide output' : 'Show output'}</button>}</p>
    {output && open && <pre id={outputId}>{output}</pre>}
  </div>
}
