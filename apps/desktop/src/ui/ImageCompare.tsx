// A changed picture in the review: the committed one and the one in the folder now, side by side.
import { useEffect, useState } from 'react'
import { rpc } from '../tauri'
import './imageCompare.css'

const PICTURE = /\.(?:png|jpe?g|gif|webp|bmp|ico|avif|svg)$/i
export const isPicture = (path: string) => PICTURE.test(path)

export function ImageCompare({ sessionId, path, revision }: { sessionId: string; path: string; revision: number }) {
  const [sides, setSides] = useState<{ before: string | null; after: string | null } | 'failed' | null>(null)
  const [sizes, setSizes] = useState<{ before?: string; after?: string }>({})
  useEffect(() => {
    let live = true
    setSides(null); setSizes({})
    void rpc<{ before: string | null; after: string | null }>('session.git.image', { sessionId, repositoryPath: path })
      .then((value) => { if (live) setSides(value) }).catch(() => { if (live) setSides('failed') })
    return () => { live = false }
  }, [sessionId, path, revision])
  if (!sides) return <p className="diff-empty" role="status">Loading the picture…</p>
  if (sides === 'failed' || (!sides.before && !sides.after)) return <p className="diff-empty">This picture can't be shown here.</p>
  const side = (key: 'before' | 'after', label: string, missing: string) => <figure className="image-compare-side">
    <figcaption>{label}{sizes[key] && <small>{sizes[key]}</small>}</figcaption>
    {sides[key] ? <img src={sides[key]} alt={`${label}: ${path}`} onLoad={(event) => { const { naturalWidth, naturalHeight } = event.currentTarget; setSizes((current) => ({ ...current, [key]: `${naturalWidth} × ${naturalHeight}` })) }} /> : <p className="diff-empty">{missing}</p>}
  </figure>
  return <div className="image-compare">{side('before', 'Before', 'Not in the last commit, or it can\'t be shown.')}{side('after', 'After', 'Deleted, or it can\'t be shown.')}</div>
}
