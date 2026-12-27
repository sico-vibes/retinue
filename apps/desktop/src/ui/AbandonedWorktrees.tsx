// Phase 3: task copies whose conversation is gone. They're only ever listed here, and
// only the owner removes one. Anything that would lose work needs a second, plain "yes".
import { useCallback, useEffect, useState } from 'react'
import { rpc } from '../tauri'
import { SettingsGroup } from './SettingsParts'
import { LoadingBlock } from './Skeleton'
import { reasonText } from './errorCopy'
import { formatBytes } from './appText'

export type AbandonedWorktree = { id: string; repo: string; path: string; branch: string; reason: 'conversation_deleted' | 'conversation_archived' | 'folder_missing'; dirtyFiles: number | null; commitsAhead: number | null; workUnknown?: boolean; lastActivityAt: string | null }

const REASONS: Record<AbandonedWorktree['reason'], string> = {
  conversation_deleted: 'Its conversation was deleted',
  conversation_archived: 'Its conversation is archived',
  folder_missing: 'Its folder is already gone',
}
const nameOf = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path
const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? '' : 's'}`

/** The daemon could not read this copy's git state (10 December 2026): it refuses to remove it, even forced, until a read works. */
export function workUnknown(item: Pick<AbandonedWorktree, 'dirtyFiles' | 'commitsAhead' | 'workUnknown'>): boolean {
  return item.workUnknown === true || item.dirtyFiles === null || item.commitsAhead === null
}

/** What removing this copy would lose, in words, or null when nothing would be. */
export function wouldLose(item: Pick<AbandonedWorktree, 'dirtyFiles' | 'commitsAhead'>, deleteBranch: boolean): string | null {
  const parts = [
    (item.dirtyFiles ?? 0) > 0 ? plural(item.dirtyFiles!, 'uncommitted file') : null,
    deleteBranch && (item.commitsAhead ?? 0) > 0 ? plural(item.commitsAhead!, 'commit') : null,
  ].filter(Boolean)
  return parts.length ? parts.join(' and ') : null
}

/** Measured after the list shows, because a copy with its dependencies takes seconds to walk. */
type Sizes = { items: Record<string, number | null>; inUse: { count: number; bytes: number | null } }

function Row({ item, bytes, onRemoved }: { item: AbandonedWorktree; bytes?: number | null; onRemoved: () => void }) {
  const unknown = workUnknown(item)
  const [deleteBranch, setDeleteBranch] = useState(item.commitsAhead === 0)
  const [confirming, setConfirming] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const lose = wouldLose(item, deleteBranch)
  const remove = async () => {
    setBusy(true); setProblem(null)
    try {
      const reply = await rpc<{ removed?: boolean; detail?: string }>('worktree.removeAbandoned', { id: item.id, deleteBranch, force: !!lose, confirm: true })
      if (reply?.removed === false) { setProblem(reply.detail ?? 'That task copy could not be removed.'); setBusy(false); setConfirming(false); return }
      onRemoved()
    } catch (reason) { setProblem(reasonText(reason, 'That task copy could not be removed.')); setBusy(false); setConfirming(false) }
  }
  const facts = [bytes ? formatBytes(bytes) : null, REASONS[item.reason], unknown ? 'Retinue couldn’t read its changes, so it keeps it' : null, (item.dirtyFiles ?? 0) > 0 ? `${plural(item.dirtyFiles!, 'uncommitted file')}` : null, (item.commitsAhead ?? 0) > 0 ? `${plural(item.commitsAhead!, 'commit')} ahead` : null].filter(Boolean).join(' · ')
  return <li className="worktree-row">
    <div className="worktree-copy">
      <strong title={item.path}>{nameOf(item.repo)} / {nameOf(item.path)}</strong>
      <small>{facts}</small>
      <small className="worktree-branch" title={item.branch}>{item.branch}</small>
      {problem && <small className="new-project-error" role="alert">{problem}</small>}
    </div>
    <div className="worktree-actions">
      <label className="worktree-branch-choice"><input type="checkbox" checked={deleteBranch} disabled={busy} onChange={(event) => { setDeleteBranch(event.target.checked); setConfirming(false) }} /><span>Delete its branch</span></label>
      {confirming && lose
        ? <span className="worktree-confirm" role="group" aria-label={`Remove ${nameOf(item.path)}?`}>
          <span>{lose} will be lost.</span>
          <button type="button" className="ghost-button small" autoFocus disabled={busy} onClick={() => setConfirming(false)}>Keep</button>
          <button type="button" className="secondary-button small worktree-remove" disabled={busy} onClick={() => void remove()}>{busy ? 'Removing…' : 'Remove anyway'}</button>
        </span>
        : <button type="button" className="secondary-button small" disabled={busy || unknown} title={unknown ? 'Its changes couldn’t be read, so removing it could lose work. Check again once the folder is readable.' : undefined} onClick={() => { if (lose) setConfirming(true); else void remove() }}>{busy ? 'Removing…' : 'Remove'}</button>}
    </div>
  </li>
}

export function AbandonedWorktrees() {
  const [items, setItems] = useState<AbandonedWorktree[] | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [sizes, setSizes] = useState<Sizes | null>(null)
  const load = useCallback(() => {
    setProblem(null)
    void rpc<Sizes>('worktree.sizes', {}).then((reply) => { if (reply?.items && reply.inUse) setSizes(reply) }).catch(() => undefined)
    return rpc<{ items?: AbandonedWorktree[] }>('worktree.abandoned', {})
      .then((reply) => setItems(Array.isArray(reply?.items) ? reply.items : []))
      .catch(() => { setItems([]); setProblem('The task copies could not be listed.') })
  }, [])
  useEffect(() => { void load() }, [load])
  return <SettingsGroup title="Leftover task copies" action={<button type="button" className="ghost-button small" disabled={items === null} onClick={() => { setItems(null); void load() }}>Check again</button>}>
    {items === null
      ? <LoadingBlock label="Looking…" lines={2} />
      : problem
        ? <p className="settings-empty" role="status">{problem}</p>
        : !items.length
          ? <p className="settings-empty" role="status">No leftover task copies. Each one still belongs to a conversation.</p>
          : <>
            <p className="settings-empty">No conversation uses these copies. Retinue never removes one by itself.</p>
            <ul className="worktree-list">{items.map((item) => <Row key={item.id} item={item} bytes={sizes?.items[item.id]} onRemoved={() => void load()} />)}</ul>
          </>}
    {sizes && sizes.inUse.count > 0 && <p className="settings-empty" role="status">{sizes.inUse.count === 1 ? '1 task copy is' : `${sizes.inUse.count} task copies are`} in use{sizes.inUse.bytes ? `, ${formatBytes(sizes.inUse.bytes)} on disk` : ''}.</p>}
  </SettingsGroup>
}
