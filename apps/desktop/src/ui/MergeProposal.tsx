// The body of a "Merge a task" card (owner, 3 December 2026: "not that tall, icons and
// a bit of colour for + − and files"). One line for the task, one for branch → base,
// one for the totals with a small diffstat, and a short file list that opens to all.
import { useEffect, useState, type ReactNode } from 'react'
import { ArrowRight, ChevronDown, FileDiff, FilePlus2, FileText, GitBranch, TriangleAlert } from 'lucide-react'
import { createPortal } from 'react-dom'
import { rpc } from '../tauri'
import { reasonText } from './errorCopy'
import { useDialogAccessibility } from './dialogFocus'

export interface MergeFileStat { path: string; added: number | null; removed: number | null; isNew: boolean }
export interface MergeTotals { files: number; added: number | null; removed: number | null }

/** Files shown before "Show all"; the card stays short for an 80-file merge. */
export const MERGE_FILES_SHOWN = 5

const text = (value: unknown) => typeof value === 'string' ? value : ''
const count = (value: unknown) => typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : null

/** Per-file rows from `fileStats` when the daemon sent them, else the bare `files` list. */
export function mergeFileStats(draft: Record<string, unknown>): MergeFileStat[] {
  const stats = Array.isArray(draft.fileStats) ? draft.fileStats : []
  if (stats.length > 0) {
    return stats.flatMap((item) => {
      const row = (item ?? {}) as Record<string, unknown>
      const path = text(row.path)
      return path ? [{ path, added: count(row.added), removed: count(row.removed), isNew: row.new === true }] : []
    })
  }
  const files = Array.isArray(draft.files) ? draft.files.map(text).filter(Boolean) : []
  return files.map((path) => ({ path, added: null, removed: null, isNew: false }))
}

/**
 * Totals from the summary line the daemon writes (`80 files changed, +13648 −336, 2 new`),
 * or the older `3 files changed, 212 insertions, 4 deletions`; the file rows fill a gap.
 */
export function mergeTotals(summary: string, files: readonly MergeFileStat[]): MergeTotals {
  const number = (pattern: RegExp) => { const match = summary.match(pattern); return match ? Number(match[1]) : null }
  const sum = (key: 'added' | 'removed') => files.some((file) => file[key] !== null) ? files.reduce((total, file) => total + (file[key] ?? 0), 0) : null
  return {
    files: number(/(\d+)\s+files?\s+changed/) ?? files.length,
    added: number(/\+(\d+)/) ?? number(/(\d+)\s+insertions?/) ?? sum('added'),
    removed: number(/[−-](\d+)/) ?? number(/(\d+)\s+deletions?/) ?? sum('removed'),
  }
}

/** Five blocks split by added and removed lines, as on a code host. */
export function diffBlocks(added: number, removed: number): Array<'add' | 'del' | 'none'> {
  const total = added + removed
  if (total === 0) return ['none', 'none', 'none', 'none', 'none']
  const adds = Math.round((added / total) * 5)
  const dels = Math.min(5 - adds, Math.round((removed / total) * 5))
  return [...Array(adds).fill('add'), ...Array(dels).fill('del'), ...Array(5 - adds - dels).fill('none')]
}

const thousands = (value: number) => value.toLocaleString('en-US')

function splitPath(path: string) {
  const at = path.lastIndexOf('/')
  return at < 0 ? { folder: '', name: path } : { folder: path.slice(0, at + 1), name: path.slice(at + 1) }
}

/** Branch → base, shown on the right of the card's header (owner, 3 December 2026). */
export function MergeBranches({ draft }: { draft: Record<string, unknown> }) {
  return <p className="merge-branches" aria-label={`Merge ${text(draft.branch)} into ${text(draft.baseBranch)}`} data-merge-branches>
    <span className="merge-branch" title={text(draft.branch)}><GitBranch size={12} aria-hidden="true" /><bdi>{text(draft.branch)}</bdi></span>
    <ArrowRight size={13} className="merge-arrow" aria-hidden="true" />
    <span className="merge-branch is-base" title={text(draft.baseBranch)}><GitBranch size={12} aria-hidden="true" /><bdi>{text(draft.baseBranch)}</bdi></span>
  </p>
}

export function MergeProposal({ draft, avatar }: { draft: Record<string, unknown>; avatar?: ReactNode }) {
  const [open, setOpen] = useState(false)
  const files = mergeFileStats(draft)
  const totals = mergeTotals(text(draft.diffSummary), files)
  const shown = open ? files : files.slice(0, MERGE_FILES_SHOWN)
  const hidden = Math.max(totals.files, files.length) - shown.length
  const task = text(draft.taskTitle) || text(draft.botName) || 'A task'
  const hasCounts = totals.added !== null || totals.removed !== null
  const name = text(draft.botName)

  return <div className="merge-proposal" data-merge-proposal>
    <p className="merge-task">
      <strong>{task}</strong>
      {name && text(draft.taskTitle) && <span className="merge-by">by {avatar && <span className="merge-avatar" aria-hidden="true">{avatar}</span>}<span data-merge-employee>{name}</span></span>}
    </p>
    {files.length > 0 && <ul className={`merge-files${open ? ' is-open' : ''}`} aria-label="Changed files">
      {shown.map((file) => {
        const { folder, name: fileName } = splitPath(file.path)
        const Icon = file.isNew ? FilePlus2 : FileText
        return <li key={file.path} title={file.path} data-merge-file>
          <Icon size={13} className={file.isNew ? 'is-new' : undefined} aria-hidden="true" />
          <span className="merge-file-path"><span className="merge-file-folder"><bdi dir="ltr">{folder}</bdi></span><span className="merge-file-name">{fileName}</span></span>
          {(file.added !== null || file.removed !== null) && <span className="merge-file-counts">
            {!!file.added && <span className="merge-add">+{thousands(file.added)}</span>}
            {!!file.removed && <span className="merge-del">−{thousands(file.removed)}</span>}
          </span>}
          {file.isNew && file.added === null && <span className="merge-file-counts merge-muted">new</span>}
        </li>
      })}
    </ul>}
    <div className="merge-foot">
      {files.length > MERGE_FILES_SHOWN && <button type="button" className="ghost-button small merge-more" aria-expanded={open} onClick={() => setOpen(!open)}>
        <ChevronDown size={13} aria-hidden="true" className={open ? 'is-open' : undefined} />{open ? 'Show fewer' : `Show ${files.length - shown.length} more`}
      </button>}
      {hidden > 0 && (open || files.length <= MERGE_FILES_SHOWN) && <small className="merge-muted">{hidden} more {hidden === 1 ? 'file is' : 'files are'} not listed.</small>}
      <p className="merge-totals" data-merge-totals>
        <FileDiff size={13} aria-hidden="true" />
        <span>{totals.files} {totals.files === 1 ? 'file' : 'files'}</span>
        {hasCounts && <>
          <span className="merge-add">+{thousands(totals.added ?? 0)}</span>
          <span className="merge-del">−{thousands(totals.removed ?? 0)}</span>
          <span className="merge-blocks" aria-hidden="true">{diffBlocks(totals.added ?? 0, totals.removed ?? 0).map((kind, index) => <i key={index} className={`is-${kind}`} />)}</span>
        </>}
        {!hasCounts && !files.length && <span className="merge-muted">{text(draft.diffSummary) || 'No summary'}</span>}
      </p>
    </div>
  </div>
}

/** The owner's words for what auto-merge does, shown before it can be turned on (AGENTS.md, 3 December 2026, later). */
export const AUTO_MERGE_POINTS = [
  'Tasks in this repository merge into their base branch as soon as they finish, without this card.',
  'Retinue merges only when git can do it cleanly and the base checkout has no uncommitted changes. A conflict still asks you here.',
  'Nothing is pushed. The task\'s separate copy and branch are removed after the merge.',
  'You can turn it off in the project\'s settings at any time. It applies from the next task.',
] as const

const repoName = (repo: string) => repo.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || repo

/** The footer switch: off until the owner reads what it means and agrees (`proposal.autoMerge.*`). */
export function AutoMergeSwitch({ repo }: { repo: string }) {
  const [enabled, setEnabled] = useState<boolean | null>(null)
  const [asking, setAsking] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  useEffect(() => {
    if (!repo) return
    let live = true
    void rpc<{ enabled?: boolean }>('proposal.autoMerge.get', { repo }).then((result) => { if (live) setEnabled(result?.enabled === true) }).catch(() => { if (live) setEnabled(false) })
    return () => { live = false }
  }, [repo])
  const save = async (next: boolean) => {
    setProblem(null)
    try {
      const result = await rpc<{ enabled?: boolean }>('proposal.autoMerge.set', { repo, enabled: next, confirm: next })
      setEnabled(result?.enabled === true)
      setAsking(false)
    } catch (reason) { setProblem(reasonText(reason, 'Auto-merge could not be changed.')) }
  }
  if (!repo || enabled === null) return null
  return <>
    <span className="merge-auto">
      <button type="button" className={`toggle ${enabled ? 'on' : ''}`} role="switch" aria-checked={enabled} aria-label="Auto-merge this repository" data-auto-merge onClick={() => { if (enabled) void save(false); else setAsking(true) }}><i /></button>
      <span title={`Auto-merge finished tasks in ${repoName(repo)}`}>Auto-merge</span>
      {problem && <small className="proposal-error" role="alert">{problem}</small>}
    </span>
    {asking && createPortal(<AutoMergeConfirm repo={repo} onCancel={() => setAsking(false)} onConfirm={() => save(true)} />, document.body)}
  </>
}

export function AutoMergeConfirm({ repo, onCancel, onConfirm }: { repo: string; onCancel: () => void; onConfirm: () => Promise<void> }) {
  const { ref, close } = useDialogAccessibility(onCancel)
  const [agreed, setAgreed] = useState(false)
  const [busy, setBusy] = useState(false)
  return <div className="sheet-backdrop update-confirm-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <section ref={ref} className="blob-dialog auto-merge-dialog" role="dialog" aria-modal="true" aria-labelledby="auto-merge-title" tabIndex={-1} data-auto-merge-confirm>
      <h2 id="auto-merge-title"><TriangleAlert size={16} aria-hidden="true" />Turn on auto-merge for {repoName(repo)}?</h2>
      <ul className="auto-merge-points">{AUTO_MERGE_POINTS.map((point) => <li key={point}>{point}</li>)}</ul>
      <label className="auto-merge-agree"><input type="checkbox" checked={agreed} onChange={(event) => setAgreed(event.target.checked)} data-auto-merge-agree />I understand that finished tasks will be merged without asking me.</label>
      <div className="blob-dialog-actions">
        <button type="button" className="secondary-button" data-dialog-initial-focus onClick={close}>Cancel</button>
        <button type="button" className="primary-button" disabled={!agreed || busy} onClick={() => { setBusy(true); void onConfirm().finally(() => setBusy(false)) }}>Turn on auto-merge</button>
      </div>
    </section>
  </div>
}
