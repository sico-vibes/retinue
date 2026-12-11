// The state and helpers behind the media viewer. Kept apart from the viewer
// itself so a message that only names a file does not load the lightbox.
import { useEffect, useState, useSyncExternalStore } from 'react'
import { rpc } from '../tauri'

/** Which conversation (and folder) the visible messages belong to; the daemon only previews files inside that folder. */
export type MediaScope = { sessionId: string; projectPath: string | null }
let currentScope: MediaScope | null = null
const scopeListeners = new Set<() => void>()
/** The window shows one conversation at a time; the shell sets it here so message renderers need no extra props. */
export function setMediaScope(scope: MediaScope | null) {
  if (currentScope?.sessionId === scope?.sessionId && currentScope?.projectPath === scope?.projectPath) return
  currentScope = scope
  scopeListeners.forEach((listener) => listener())
}
/** The scope right now, for code outside React such as opening the document panel. */
export function getMediaScope(): MediaScope | null { return currentScope }
export function useMediaScope(): MediaScope | null {
  return useSyncExternalStore((listener) => { scopeListeners.add(listener); return () => { scopeListeners.delete(listener) } }, () => currentScope)
}

export type MediaReply = {
  status: 'ok' | 'unavailable' | 'unsupported' | 'blocked' | 'tooLarge'
  reason?: string | null
  name?: string
  relativePath?: string | null
  kind?: 'image' | 'audio' | 'video' | 'pdf' | 'text' | 'unsupported'
  mediaType?: string | null
  size?: number | null
  dataUrl?: string | null
  text?: string | null
  truncated?: boolean
  language?: string | null
}

const previewable = /\.(png|jpe?g|gif|webp|bmp|ico|svg|avif|mp3|wav|og[ag]|m4a|aac|flac|opus|mp4|webm|mov|m4v|ogv|pdf|txt|md|markdown|json|jsonc|csv|tsv|log|ya?ml|toml|ini|xml|html?|css|scss|jsx?|tsx?|mjs|cjs|rs|py|go|java|c|h|cpp|hpp|cs|rb|php|sh|ps1|bat|sql|diff|patch)$/i
export function isPreviewablePath(path: string): boolean { return previewable.test(path) }

/** True when the string names a file inside the project rather than a web address. */
export function isLocalPath(src: string): boolean {
  return !/^[a-z][a-z0-9+.-]*:\/\//i.test(src) && !/^(data|javascript|file|blob|vbscript):/i.test(src) && src.length <= 1024 && !src.includes('\0')
}

const cache = new Map<string, MediaReply>()
const CACHE_LIMIT = 16
const CACHE_ENTRY_BYTES = 1_500_000

export function formatSize(bytes: number | null | undefined) {
  if (typeof bytes !== 'number') return ''
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(bytes < 10240 ? 1 : 0)} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}

export type MediaReplyState = { phase: 'loading' } | { phase: 'error'; message: string } | { phase: 'done'; reply: MediaReply }

/** `source` is a file in the conversation's folder, or a generated image the daemon recorded for it. */
function usePreviewReply(sessionId: string | null, source: { path: string } | { mediaId: string } | null): MediaReplyState {
  const [state, setState] = useState<MediaReplyState>({ phase: 'loading' })
  const name = source ? ('path' in source ? `path\n${source.path}` : `media\n${source.mediaId}`) : null
  useEffect(() => {
    if (!source) return
    if (!sessionId) { setState({ phase: 'error', message: 'Previews need an open conversation.' }); return }
    const key = `${sessionId}\n${name}`
    const hit = cache.get(key)
    if (hit) { setState({ phase: 'done', reply: hit }); return }
    let live = true
    setState({ phase: 'loading' })
    rpc<MediaReply>('media.preview', { sessionId, ...source })
      .then((reply) => {
        if (!live) return
        // A generated image's file can come back, so only a real image is remembered.
        const keep = 'path' in source || reply.status === 'ok'
        if (keep && (reply.dataUrl?.length ?? 0) + (reply.text?.length ?? 0) <= CACHE_ENTRY_BYTES) {
          if (cache.size >= CACHE_LIMIT) cache.delete(cache.keys().next().value as string)
          cache.set(key, reply)
        }
        setState({ phase: 'done', reply })
      })
      .catch((reason) => { if (live) setState({ phase: 'error', message: reason instanceof Error ? reason.message : String(reason) }) })
    return () => { live = false }
  }, [sessionId, name])
  return state
}

export function useMediaReply(scope: MediaScope | null, path: string) {
  return usePreviewReply(scope?.sessionId ?? null, { path })
}

/** A project file's preview for a given conversation. Pass null for no file. */
export function useFilePreview(sessionId: string | null, path: string | null): MediaReplyState {
  return usePreviewReply(sessionId, path ? { path } : null)
}

/** A generated image's preview. Pass null until the image is ready, so nothing is asked for early. */
export function useGeneratedMediaReply(sessionId: string | null | undefined, mediaId: string | null): MediaReplyState {
  return usePreviewReply(sessionId ?? null, mediaId ? { mediaId } : null)
}
