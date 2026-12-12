// The viewer and its lightbox are large and most messages use neither, so the
// entry loads these wrappers instead; the viewer arrives when something shows.
import { lazy, Suspense } from 'react'

const MediaPreviewView = lazy(() => import('./MediaPreview').then((module) => ({ default: module.MediaPreview })))
const MediaDialogView = lazy(() => import('./MediaPreview').then((module) => ({ default: module.MediaDialog })))
const ViewerView = lazy(() => import('./MediaPreview').then((module) => ({ default: module.Viewer })))

/** One local file shown in chat. The placeholder keeps the card's height while the viewer loads. */
export function LazyMediaPreview({ path, alt }: { path: string; alt?: string }) {
  return <Suspense fallback={<div className="media-card loading" aria-busy="true" aria-label={`Loading ${alt?.trim() || path}`} />}><MediaPreviewView path={path} alt={alt} /></Suspense>
}

/** A preview in a dialog over the window; nothing to hold, it opens over the page. */
export function LazyMediaDialog({ path, title, onClose }: { path: string; title: string; onClose: () => void }) {
  return <Suspense fallback={null}><MediaDialogView path={path} title={title} onClose={onClose} /></Suspense>
}

/** The enlarged-image lightbox. */
export function LazyViewer({ src, name, onClose }: { src: string; name: string; onClose: () => void }) {
  return <Suspense fallback={null}><ViewerView src={src} name={name} onClose={onClose} /></Suspense>
}
