import { Suspense, lazy, useEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { ImageLightbox } from './ImageLightbox'
import { AlertCircle, FileText, ImageOff, LoaderCircle, Music2, Video, X } from 'lucide-react'
import { useDialogAccessibility } from './dialogFocus'
import { revealInExplorer } from '../tauri'
import { formatSize, useMediaReply, useMediaScope, type MediaReply } from './mediaScope'

// pdf.js is large, so it loads only when a PDF is actually shown.
const PdfViewer = lazy(() => import('./PdfViewer'))

/** data: URL to a Blob without fetch (the CSP's connect-src has no data:), so large audio and video do not sit in the DOM as text. */
function blobUrlFor(dataUrl: string): string | null {
  const match = /^data:([^;,]+);base64,(.*)$/s.exec(dataUrl)
  if (!match) return null
  try {
    const binary = atob(match[2]!)
    const bytes = new Uint8Array(binary.length)
    for (let index = 0; index < binary.length; index += 1) bytes[index] = binary.charCodeAt(index)
    return URL.createObjectURL(new Blob([bytes], { type: match[1]! }))
  } catch { return null }
}

function Card({ icon, name, line, children, tone }: { icon: ReactNode; name: string; line: string; children?: ReactNode; tone?: 'error' }) {
  return <div className={`media-card${tone ? ` ${tone}` : ''}`}><span className="media-card-icon" aria-hidden="true">{icon}</span><span className="media-card-text"><strong title={name}>{name}</strong><small>{line}</small></span>{children}</div>
}

/** Kept as the name other modules import; the viewer itself is `ImageLightbox`. */
export function Viewer({ src, name, onClose }: { src: string; name: string; onClose: () => void }) {
  return <ImageLightbox src={src} name={name} onClose={onClose} />
}

function PlayableMedia({ reply, kind }: { reply: MediaReply; kind: 'audio' | 'video' }) {
  const [url, setUrl] = useState<string | null>(null)
  useEffect(() => {
    const made = reply.dataUrl ? blobUrlFor(reply.dataUrl) : null
    setUrl(made)
    return () => { if (made) URL.revokeObjectURL(made) }
  }, [reply.dataUrl])
  const name = reply.name ?? (kind === 'audio' ? 'Audio' : 'Video')
  if (!url) return <Card tone="error" icon={<AlertCircle size={16} />} name={name} line="This file could not be prepared for playback." />
  return kind === 'audio'
    ? <figure className="media-player audio"><figcaption><Music2 size={13} aria-hidden="true" /><span title={name}>{name}</span><small>{formatSize(reply.size)}</small></figcaption><audio controls preload="metadata" src={url} aria-label={name} /></figure>
    : <figure className="media-player video"><video controls preload="metadata" src={url} aria-label={name} /><figcaption><Video size={13} aria-hidden="true" /><span title={name}>{name}</span><small>{formatSize(reply.size)}</small></figcaption></figure>
}

function TextPreview({ reply }: { reply: MediaReply }) {
  const [all, setAll] = useState(false)
  const lines = (reply.text ?? '').split('\n')
  const long = lines.length > 18
  const shown = all || !long ? reply.text ?? '' : lines.slice(0, 18).join('\n')
  const name = reply.name ?? 'File'
  return <figure className="media-text">
    <figcaption><FileText size={13} aria-hidden="true" /><span title={reply.relativePath ?? name}>{reply.relativePath ?? name}</span><small>{reply.language ? `${reply.language} · ` : ''}{formatSize(reply.size)}{reply.truncated ? ' · first 256 KB' : ''}</small></figcaption>
    <pre tabIndex={0} aria-label={`${name}, text preview`}><code>{shown}</code></pre>
    {long && <button type="button" className="media-more" onClick={() => setAll((value) => !value)}>{all ? 'Show fewer lines' : `Show all ${lines.length} lines`}</button>}
  </figure>
}

/**
 * One local file shown in chat. The daemon decides whether the path is allowed (inside the conversation's folder,
 * not a secret, a type it recognises, a size it can send); every other outcome is a labelled card, never a blank gap.
 */
export function MediaPreview({ path, alt }: { path: string; alt?: string }) {
  const scope = useMediaScope()
  const state = useMediaReply(scope, path)
  const [open, setOpen] = useState(false)
  const trigger = useRef<HTMLButtonElement>(null)
  const label = alt?.trim() || path.split(/[\\/]/).pop() || path
  if (state.phase === 'loading') return <div className="media-card loading" aria-busy="true" aria-label={`Loading ${label}`}><LoaderCircle size={15} className="spinning" aria-hidden="true" /><span>Loading {label}</span></div>
  if (state.phase === 'error') return <Card tone="error" icon={<AlertCircle size={16} />} name={label} line={state.message || 'This file could not be previewed.'} />
  const { reply } = state
  const name = reply.name ?? label
  if (reply.status !== 'ok') return <Card tone={reply.status === 'unsupported' ? undefined : 'error'} icon={reply.kind === 'image' ? <ImageOff size={16} /> : <FileText size={16} />} name={name} line={reply.reason ?? 'This file cannot be previewed.'} />
  if (reply.kind === 'image' && reply.dataUrl) {
    return <figure className="media-image">
      <button ref={trigger} type="button" aria-label={`Open ${name}`} onClick={() => setOpen(true)}><img src={reply.dataUrl} alt={alt?.trim() || name} /></button>
      <figcaption><span title={reply.relativePath ?? name}>{reply.relativePath ?? name}</span><small>{formatSize(reply.size)}</small></figcaption>
      {open && <Viewer src={reply.dataUrl} name={name} onClose={() => { setOpen(false); requestAnimationFrame(() => trigger.current?.focus()) }} />}
    </figure>
  }
  if (reply.kind === 'audio' || reply.kind === 'video') return <PlayableMedia reply={reply} kind={reply.kind} />
  if (reply.kind === 'text') return <TextPreview reply={reply} />
  if (reply.kind === 'pdf' && reply.dataUrl) {
    const reveal = () => void revealInExplorer(reply.relativePath ?? name, scope?.projectPath ?? null).catch(() => undefined)
    return <Suspense fallback={<div className="media-card loading" aria-busy="true"><LoaderCircle size={15} className="spinning" aria-hidden="true" /><span>Opening {name}…</span></div>}>
      <PdfViewer dataUrl={reply.dataUrl} name={name} size={reply.size} onReveal={reveal} />
    </Suspense>
  }
  return <Card icon={<FileText size={16} />} name={name} line="This file cannot be previewed." />
}

/** One preview in a dialog over the window (Escape or the backdrop closes it, focus returns to where it was). */
export function MediaDialog({ path, title, onClose }: { path: string; title: string; onClose: () => void }) {
  const { ref, close } = useDialogAccessibility(onClose)
  // Escape closes this alone, never the page or sheet behind it.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); close() } }
    document.addEventListener('keydown', onKeyDown, true)
    return () => document.removeEventListener('keydown', onKeyDown, true)
  }, [close])
  return createPortal(<div className="media-dialog-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <section ref={ref} tabIndex={-1} className="media-dialog" role="dialog" aria-modal="true" aria-label={title}>
      <header><strong title={path}>{title}</strong><button data-dialog-initial-focus type="button" className="icon-button" aria-label="Close preview" onClick={close}><X size={16} aria-hidden="true" /></button></header>
      <div className="media-dialog-body"><MediaPreview path={path} /></div>
    </section>
  </div>, document.body)
}
