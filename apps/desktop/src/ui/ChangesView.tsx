// Phase 3: the review screen. Every changed file in the conversation's folder against
// HEAD, with its whole diff, stage and discard per file, and comments for the bot.
// The daemon decides what is allowed and takes the folder from the conversation: this
// only ever names a conversation and a path the repository itself listed.
import { useEffect, useMemo, useState, type KeyboardEvent } from 'react'
import { Check, FolderGit2, GitPullRequest, LoaderCircle, MessageSquare, TriangleAlert, Undo2, X } from 'lucide-react'
import { rpc } from '../tauri'
import { useDialogAccessibility } from './dialogFocus'
import { ImageCompare, isPicture } from './ImageCompare'
import { DiffBody, DiffModeSwitch, commentsMessage, useDiffMode, type LineComment } from './DiffBody'
import { normalizeRepository, type RepositoryFile, type RepositoryState } from './sessionRepository'
import { pushUndoToast } from './undo'
import './changesView.css'
import { FileTypeIcon } from './FileTypeIcon'
import { reasonText } from './errorCopy'
import { Button, EmptyState, Segments } from './parts'

type FileDiff = { diff: string | null; truncated: boolean; binary: boolean; change?: string }
/** What the review screen compares. The daemon says which of these have anything to show. */
export type ReviewScope = 'uncommitted' | 'turn' | 'branch' | 'commit'
const SCOPE_LABEL: Record<ReviewScope, string> = { uncommitted: 'Uncommitted', turn: 'Last turn', branch: 'Branch', commit: 'Last commit' }
const SCOPE_EMPTY: Record<ReviewScope, string> = { uncommitted: 'Nothing changed since the last commit', turn: 'That turn changed no files', branch: 'This branch has no changes against its base', commit: 'The last commit changed no files' }
type ScopeInfo = { scope: ReviewScope; available: boolean; reason: string | null; lastTurnId: string | null }

export function parseScopes(reply: unknown): ScopeInfo[] {
  const list = (reply as { scopes?: unknown } | null)?.scopes
  if (!Array.isArray(list)) return []
  return list.flatMap((item): ScopeInfo[] => {
    const row = item as Record<string, unknown>
    if (!['uncommitted', 'turn', 'branch', 'commit'].includes(String(row.scope))) return []
    return [{ scope: row.scope as ReviewScope, available: row.available === true, reason: typeof row.reason === 'string' ? row.reason : null, lastTurnId: typeof row.lastTurnId === 'string' ? row.lastTurnId : null }]
  })
}

type Staged = RepositoryFile['staged']

const CHANGE_LETTER: Record<RepositoryFile['change'], string> = { added: 'A', modified: 'M', deleted: 'D', renamed: 'R' }
const CHANGE_WORD: Record<RepositoryFile['change'], string> = { added: 'Added', modified: 'Modified', deleted: 'Deleted', renamed: 'Renamed' }
const count = (value: number | null) => value === null ? null : value.toLocaleString()
/** A file counts as viewed only while its change stays the one that was viewed. */
const viewedKey = (file: RepositoryFile) => `${file.repositoryPath}:${file.change}:${file.addedLines}:${file.removedLines}:${file.stamp ?? ''}`
const NOT_A_REPOSITORY = /not a git repository/i
const nameOf = (path: string) => path.split('/').pop() || path
const folderOf = (path: string) => { const at = path.lastIndexOf('/'); return at > 0 ? path.slice(0, at) : '' }

function StageBox({ state, name, disabled, onChange }: { state: Staged; name: string; disabled: boolean; onChange: (staged: boolean) => void }) {
  return <input type="checkbox" className="changes-stage" aria-label={`Stage ${name}`} title={state === 'partial' ? 'Partly staged' : state === 'all' ? 'Staged' : 'Not staged'} disabled={disabled} checked={state === 'all'} ref={(node) => { if (node) node.indeterminate = state === 'partial' }} onChange={(event) => onChange(event.target.checked)} />
}

/** Comments not sent yet, by conversation, so closing the review does not lose them. */
const unsentComments = new Map<string, LineComment[]>()
/** Files marked viewed, by conversation, so closing the review to answer someone does not start it again. */
const viewedFiles = new Map<string, ReadonlySet<string>>()

export function ChangesView({ sessionId, initialPath, initialScope = 'uncommitted', initialTurnId = null, botName, onClose, onSendComments, onCreatePr }: {
  sessionId: string
  initialPath?: string | null
  /** Where the screen opens: a turn's Review opens on that turn (29 November 2026). */
  initialScope?: ReviewScope
  /** With the turn scope: the turn to show, when it isn't the last one. */
  initialTurnId?: string | null
  botName: string
  onClose: () => void
  /** Sends the comments as an ordinary message; rejects when the daemon refuses it. */
  onSendComments: (text: string) => Promise<void>
  onCreatePr?: (repository: RepositoryState) => void
}) {
  const { ref, close } = useDialogAccessibility(onClose)
  const [repository, setRepository] = useState<RepositoryState | null>(null)
  const [failure, setFailure] = useState<string | null>(null)
  /** The repository itself could not be read: said once, in the diff's place. */
  const [unreadable, setUnreadable] = useState<string | null>(null)
  const [reading, setReading] = useState(true)
  const [viewed, setViewed] = useState<ReadonlySet<string>>(() => viewedFiles.get(sessionId) ?? new Set())
  useEffect(() => { if (viewed.size) viewedFiles.set(sessionId, viewed); else viewedFiles.delete(sessionId) }, [sessionId, viewed])
  const [selected, setSelected] = useState<string | null>(initialPath ?? null)
  const [diff, setDiff] = useState<{ path: string; value: FileDiff } | { path: string; error: string } | null>(null)
  const [mode, setMode] = useDiffMode()
  const [busy, setBusy] = useState(false)
  const [discarding, setDiscarding] = useState(false)
  const [comments, setComments] = useState<LineComment[]>(() => unsentComments.get(sessionId) ?? [])
  useEffect(() => { if (comments.length) unsentComments.set(sessionId, comments); else unsentComments.delete(sessionId) }, [sessionId, comments])
  const [sending, setSending] = useState(false)
  const [revision, setRevision] = useState(0)
  const [scope, setScope] = useState<ReviewScope>(initialScope)
  const [scopes, setScopes] = useState<ScopeInfo[]>([])
  /** For the branch scope: the daemon's own sentence for what it compared against. */
  const [baseHow, setBaseHow] = useState<string | null>(null)
  const latestTurnId = scopes.find((item) => item.scope === 'turn')?.lastTurnId ?? null
  const lastTurnId = initialTurnId ?? latestTurnId
  // Staging and discarding act on the working tree, so they belong to the uncommitted scope only.
  const working = scope === 'uncommitted'
  const scopeParams = working ? {} : { scope, ...(scope === 'turn' && lastTurnId ? { turnId: lastTurnId } : {}) }
  const scopeKey = JSON.stringify(scopeParams)

  // Which scopes have anything to show. A daemon that doesn't know the call simply offers no switch.
  useEffect(() => {
    let live = true
    void rpc('session.git.scopes', { sessionId }).then((raw) => { if (live) setScopes(parseScopes(raw)) }).catch(() => { if (live) setScopes([]) })
    return () => { live = false }
  }, [sessionId, revision])

  useEffect(() => {
    let live = true
    setReading(true)
    void rpc('session.repository', { sessionId, ...scopeParams }).then((raw) => {
      if (!live) return
      const how = (raw as { base?: { how?: unknown } | null } | null)?.base?.how
      setBaseHow(typeof how === 'string' ? how : null)
      const next = normalizeRepository(raw)
      if (!next) { setUnreadable('Its answer made no sense to Retinue.'); return }
      setUnreadable(next.error && !(NOT_A_REPOSITORY.test(next.error) && !next.gitRepo) ? next.error : null)
      setRepository(next)
      setSelected((current) => next.files.some((file) => file.repositoryPath === current) ? current : next.files[0]?.repositoryPath ?? null)
    }).catch((reason) => { if (live) setUnreadable(reasonText(reason, 'Git did not answer just now.')) }).finally(() => { if (live) setReading(false) })
    return () => { live = false }
  }, [sessionId, revision, scopeKey])

  useEffect(() => {
    if (!selected) { setDiff(null); return }
    let live = true
    setDiscarding(false)
    void rpc<FileDiff>('session.git.diff', { sessionId, repositoryPath: selected, ...scopeParams })
      .then((value) => { if (live) setDiff({ path: selected, value }) })
      .catch((reason) => { if (live) setDiff({ path: selected, error: reasonText(reason, 'This diff could not be read.') }) })
    return () => { live = false }
  }, [sessionId, selected, revision, scopeKey])

  const files = repository?.files ?? []
  const unread = unreadable !== null
  const clean = !!repository && !unread && repository.gitRepo && files.length === 0
  const file = useMemo(() => files.find((item) => item.repositoryPath === selected) ?? null, [files, selected])
  const stagedCount = files.filter((item) => item.staged === 'all').length
  const viewedCount = files.filter((item) => viewed.has(viewedKey(item))).length
  const allStaged = files.length > 0 && stagedCount === files.length

  /** Stage replies with the fresh list, so the screen never shows a guess. */
  const applyFiles = (raw: unknown) => {
    const list = (raw as { files?: unknown } | null)?.files
    if (!repository || !Array.isArray(list)) { setRevision((value) => value + 1); return }
    const next = normalizeRepository({ ...repository, files: list })
    if (next) setRepository(next)
    else setRevision((value) => value + 1)
  }
  const stage = async (paths: string[], staged: boolean) => {
    setBusy(true); setFailure(null)
    try { applyFiles(await rpc('session.git.stage', { sessionId, paths, staged })) }
    catch (reason) { setFailure(reasonText(reason, 'That could not be staged.')) }
    finally { setBusy(false) }
  }
  const discard = async (target: RepositoryFile) => {
    setBusy(true); setFailure(null); setDiscarding(false)
    try {
      const reply = await rpc<{ undoId?: string | null; name?: string; files?: unknown }>('session.git.revert', { sessionId, repositoryPath: target.repositoryPath, confirm: true })
      setComments((current) => current.filter((comment) => comment.path !== target.repositoryPath))
      setRevision((value) => value + 1)
      const undoId = reply?.undoId
      if (undoId) pushUndoToast({
        id: `git-revert-${undoId}`,
        text: `Discarded the changes to ${nameOf(target.repositoryPath)}`,
        deadline: Date.now() + 10_000,
        undo: async () => { await rpc('session.git.revertUndo', { sessionId, undoId }); setRevision((value) => value + 1) },
      })
    } catch (reason) { setFailure(reasonText(reason, 'Those changes could not be discarded.')) }
    finally { setBusy(false) }
  }
  const sendComments = async () => {
    if (!comments.length || sending) return
    setSending(true); setFailure(null)
    try { await onSendComments(commentsMessage(comments)); setComments([]); close() }
    catch (reason) { setFailure(reasonText(reason, 'The comments could not be sent.')) }
    finally { setSending(false) }
  }
  const retry = () => { setFailure(null); setRevision((value) => value + 1) }
  const toggleViewed = (target: RepositoryFile) => setViewed((current) => { const next = new Set(current), key = viewedKey(target); if (!next.delete(key)) next.add(key); return next })
  // J and K move between the files, V marks the open one viewed. Never while a comment is being written.
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.ctrlKey || event.metaKey || event.altKey || (event.target instanceof HTMLElement && event.target.matches('textarea, select, input:not([type="checkbox"]):not([type="radio"])'))) return
    const key = event.key.toLowerCase()
    if (key === 'v' && file && !event.repeat) { event.preventDefault(); toggleViewed(file); return }
    const step = key === 'j' ? 1 : key === 'k' ? -1 : 0
    const next = step ? files[files.findIndex((item) => item.repositoryPath === selected) + step] : undefined
    if (!next) return
    event.preventDefault()
    setSelected(next.repositoryPath)
    ref.current?.querySelector(`[data-file="${CSS.escape(next.repositoryPath)}"]`)?.scrollIntoView?.({ block: 'nearest' })
  }
  const body = () => {
    if (!diff || diff.path !== selected) return <p className="diff-empty"><LoaderCircle size={15} className="spinning" aria-hidden="true" /> Loading the diff…</p>
    if ('error' in diff) return <p className="diff-empty">{diff.error}</p>
    if (diff.value.binary && working && isPicture(diff.path)) return <ImageCompare sessionId={sessionId} path={diff.path} revision={revision} />
    if (diff.value.binary) return <p className="diff-empty">Binary file change. Text lines are unavailable.</p>
    if (!diff.value.diff) return <p className="diff-empty">{file?.change === 'deleted' ? 'This file was deleted, so there is no text to show.' : 'There is no text diff for this file.'}</p>
    return <>
      {diff.value.truncated && <p className="changes-note" role="status">This diff is too long to show in full.</p>}
      <DiffBody content={diff.value.diff} mode={mode} path={diff.path}
        comments={comments}
        onAddComment={(line, removed, quote, text) => setComments((current) => [...current, { id: `${diff.path}:${line}:${Date.now()}:${current.length}`, path: diff.path, line, removed, quote, text }])}
        onRemoveComment={(id) => setComments((current) => current.filter((comment) => comment.id !== id))} />
    </>
  }
  const canSeeCommit = scope !== 'commit' && scopes.some((item) => item.scope === 'commit' && item.available)
  const openScopes = scopes.filter((item) => item.available)
  return <div className="sheet-backdrop diff-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <section ref={ref} className="changes-view" role="dialog" aria-modal="true" aria-labelledby="changes-title" tabIndex={-1} onKeyDown={onKeyDown}>
      <header className="changes-head">
        <div className="changes-title">
          <h2 id="changes-title">Changes</h2>
          {repository && !unread && repository.gitRepo && <small>{repository.detached ? 'Detached HEAD' : repository.branch ?? 'Unknown branch'}{files.length > 0 && <> · {files.length}{repository.truncated ? '+' : ''} {files.length === 1 ? 'file' : 'files'} · <span className="rail-add">+{repository.addedLines.toLocaleString()}</span> <span className="rail-del">−{repository.removedLines.toLocaleString()}</span>{viewedCount > 0 && <> · {viewedCount} of {files.length} viewed</>}</>}</small>}
        </div>
        {openScopes.length > 1 && <Segments label="What to compare" value={scope} onChange={(next) => { setScope(next); setDiscarding(false) }} options={openScopes.map((item) => ({ value: item.scope, label: item.scope === 'turn' && initialTurnId && initialTurnId !== latestTurnId ? 'That turn' : SCOPE_LABEL[item.scope] }))} />}
        {files.length > 0 && !unread && <DiffModeSwitch mode={mode} onChange={setMode} />}
        {onCreatePr && repository && files.length > 0 && !unread && <Button icon={<GitPullRequest size={14} aria-hidden="true" />} onClick={() => onCreatePr(repository)}>Create PR</Button>}
        <button type="button" className="icon-button" data-dialog-initial-focus="" aria-label="Close changes" onClick={close}><X size={17} aria-hidden="true" /></button>
      </header>
      {failure && <p className="changes-error" role="alert">{failure}</p>}
      {scope === 'branch' && baseHow && <p className="changes-note" role="status">Compared with: {baseHow}</p>}
      {repository && !unread && !repository.gitRepo
        ? <EmptyState icon={FolderGit2} title="This project is not a git repository">Changes are read from git, so there is nothing to compare here.</EmptyState>
        : clean
          ? <EmptyState icon={Check} title={SCOPE_EMPTY[scope]} action={canSeeCommit ? <Button onClick={() => { setScope('commit'); setDiscarding(false) }}>See the last commit</Button> : undefined} />
          : <div className="changes-layout">
            <aside className="changes-files" aria-label="Changed files">
              {working && <label className="changes-stage-all">
                <input type="checkbox" className="changes-stage" disabled={busy || unread || !files.length} checked={allStaged} ref={(node) => { if (node) node.indeterminate = stagedCount > 0 && !allStaged }} onChange={(event) => void stage(files.map((item) => item.repositoryPath), event.target.checked)} />
                <span>{stagedCount ? `${stagedCount} staged` : 'Stage all'}</span>
              </label>}
              <ul>{files.map((item) => {
                const notes = comments.filter((comment) => comment.path === item.repositoryPath).length
                return <li key={item.repositoryPath} data-file={item.repositoryPath} data-viewed={viewed.has(viewedKey(item)) || undefined} className={item.repositoryPath === selected ? 'selected' : undefined}>
                  {working && <StageBox state={item.staged} name={item.repositoryPath} disabled={busy || unread} onChange={(staged) => void stage([item.repositoryPath], staged)} />}
                  <button type="button" className="changes-file" aria-current={item.repositoryPath === selected ? 'true' : undefined} title={item.repositoryPath} onClick={() => setSelected(item.repositoryPath)}>
                    <span className="changes-letter" data-change={item.change} title={CHANGE_WORD[item.change]}>{CHANGE_LETTER[item.change]}</span>
                    <FileTypeIcon path={item.repositoryPath} />
                    <span className="changes-name"><strong>{nameOf(item.repositoryPath)}</strong>{folderOf(item.repositoryPath) && <small>{folderOf(item.repositoryPath)}</small>}</span>
                    {notes > 0 && <span className="changes-comment-count" aria-label={`${notes} ${notes === 1 ? 'comment' : 'comments'}`}><MessageSquare size={12} aria-hidden="true" />{notes}</span>}
                    {viewed.has(viewedKey(item)) && <Check className="changes-viewed" size={14} role="img" aria-label="Viewed" />}
                    {(count(item.addedLines) ?? count(item.removedLines)) !== null && <span className="changes-counts">{count(item.addedLines) !== null && <span className="rail-add">+{count(item.addedLines)}</span>}{count(item.removedLines) !== null && <span className="rail-del">−{count(item.removedLines)}</span>}</span>}
                  </button>
                </li>
              })}</ul>
              {files.length > 1 && <p className="changes-keys"><span><kbd>J</kbd>Next</span><span><kbd>K</kbd>Previous</span><span><kbd>V</kbd>Viewed</span></p>}
            </aside>
            <div className="changes-main">
              {file && !unread && <div className="changes-file-bar">
                <code title={file.repositoryPath}>{file.repositoryPath}</code>
                <span className="changes-spacer" />
                <button type="button" className="ghost-button small" aria-pressed={viewed.has(viewedKey(file))} title="Mark viewed (V)" onClick={() => toggleViewed(file)}>{viewed.has(viewedKey(file)) && <Check size={14} aria-hidden="true" />}Viewed</button>
                {working && <button type="button" className="ghost-button small" disabled={busy} onClick={() => void stage([file.repositoryPath], file.staged !== 'all')}>{file.staged === 'all' ? 'Unstage' : 'Stage'}</button>}
                {!working ? null : discarding
                  ? <span className="changes-confirm" role="group" aria-label={`Discard the changes to ${nameOf(file.repositoryPath)}?`}>
                    <span>Discard?</span>
                    <button type="button" className="ghost-button small" autoFocus onClick={() => setDiscarding(false)}>Keep</button>
                    <button type="button" className="secondary-button small danger" disabled={busy} onClick={() => void discard(file)}>Discard</button>
                  </span>
                  : <button type="button" className="ghost-button small" disabled={busy} onClick={() => setDiscarding(true)}><Undo2 size={13} aria-hidden="true" />Discard</button>}
              </div>}
              <div className="diff-content changes-diff" role="region" aria-label={file ? `Diff for ${file.repositoryPath}` : 'Diff'} tabIndex={0}>{unread ? <EmptyState icon={TriangleAlert} title="Could not read this repository" action={<Button tone="primary" busy={reading} onClick={retry}>Try again</Button>}>{unreadable}</EmptyState> : repository ? body() : <p className="diff-empty"><LoaderCircle size={15} className="spinning" aria-hidden="true" /> Reading the repository…</p>}</div>
              {comments.length > 0 && <div className="changes-comments-bar">
                <span>{comments.length} {comments.length === 1 ? 'comment' : 'comments'} for {botName}</span>
                <button type="button" className="ghost-button small" disabled={sending} onClick={() => setComments([])}>Clear</button>
                <button type="button" className="primary-button small" disabled={sending} onClick={() => void sendComments()}>{sending ? 'Sending…' : `Send to ${botName}`}</button>
              </div>}
            </div>
          </div>}
    </section>
  </div>
}
