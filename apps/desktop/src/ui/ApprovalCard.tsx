import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Check, ChevronDown, Copy, ShieldAlert } from 'lucide-react'
import type { PermissionRequest } from '../types'
import { formatUnknownSafe } from '../types'
import { approvalChoices } from './approvalKeys'
import { CardMenu } from './CardMenu'
import { PermissionChoiceButton } from './PermissionChoiceButton'
import { permissionChoiceLabel } from './permissionChoices'
import { editSize, stepParts } from './stepLine'

/** "in 4 min" / "in 30 s" / "now" for an absolute deadline. */
export function expiresIn(deadlineMs: number, now: number): string {
  const seconds = Math.round((deadlineMs - now) / 1000)
  if (seconds <= 0) return 'now'
  if (seconds < 90) return 'in ' + seconds + ' s'
  return 'in ' + Math.round(seconds / 60) + ' min'
}

/** What a wider answer means, said beside it. A provider's own choice we do not know stays unexplained rather than guessed. */
function choiceHint(choice: string, kind: unknown): string | null {
  if (choice === 'allow_session') return 'Not asked again until this session ends.'
  if (choice === 'reject_always') return 'Says no now and to the same request later.'
  if (choice === 'allow' && kind === 'owner_computer') return 'Not asked again in this conversation.'
  return null
}

/** "~/projects/board": the home folder says nothing about where the work is. */
const shortFolder = (path: string) => path.replace(/^(?:\/(?:home|Users)\/[^/]+|[A-Za-z]:\\Users\\[^\\]+)(?=[\\/]|$)/, '~')

/** Options a reply carries to `permission.reply`. Phase 1A: an Always rule is for this project or for every project. */
export type PermissionReplyOptions = { remember?: boolean; rememberScope?: 'project' | 'bot' }

/** The step an approval belongs to (owner, 13 December 2026, after chatcn): its line, and its diff when it is an edit. */
export type ApprovalStep = { title: string; diff?: string | null }

export function ApprovalCard({ permission, onReply, focusOnMount = true, variant = 'main', step = null, asker = null, folder = null, canRemember = true, children }: {
  permission: PermissionRequest
  /** When set, the card is drawn as that step: its line, the diff or command in place, and Deny / Allow at the end. */
  step?: ApprovalStep | null
  /** Who asks, and the folder they work in: the two facts the request itself does not carry. */
  asker?: string | null
  folder?: string | null
  onReply: (choice: string, options?: PermissionReplyOptions) => boolean | void | Promise<boolean | void>
  focusOnMount?: boolean
  /** False where an Always rule cannot be saved (the phone): the card then offers only answers that work there. */
  canRemember?: boolean
  variant?: 'main' | 'companion'
  /** Drawn above the answers: the phone's own view of a change. */
  children?: ReactNode
}) {
  const cardRef = useRef<HTMLElement>(null)
  const handledShortcut = useRef<string | null>(null)
  const choices = permission.choices ?? []
  const kind = (permission as { kind?: unknown }).kind
  // The narrowest yes is the one button and the one key; every wider answer waits in the menu beside it.
  const shortcuts = approvalChoices(choices)
  const others = choices.filter((choice) => choice !== shortcuts.allow && choice !== shortcuts.deny)
  const [now, setNow] = useState(() => Date.now())
  const [copied, setCopied] = useState(false)
  // The daemon marks a request it can remember (same bot, same command or file, a safe kind); "Always allow" saves a rule.
  const rememberable = canRemember && (permission as { rememberable?: unknown }).rememberable === true && !!shortcuts.allow
  const rememberLabel = typeof (permission as { rememberLabel?: unknown }).rememberLabel === 'string' ? String((permission as { rememberLabel?: unknown }).rememberLabel) : ''
  // Phase 1A: a request that knows its conversation's project can be remembered for that project only.
  const projectName = typeof (permission as { projectName?: unknown }).projectName === 'string' ? String((permission as { projectName?: unknown }).projectName).trim() : ''
  const command = typeof permission.command === 'string' && permission.command.trim() ? permission.command : null
  const detail = typeof permission.detail === 'string' ? permission.detail : typeof permission.description === 'string' ? permission.description : null
  const tool = typeof permission.tool === 'string' ? permission.tool : null
  const deadline = typeof permission.expiresAt === 'string' ? Date.parse(permission.expiresAt) : Number.NaN
  useEffect(() => {
    if (!Number.isFinite(deadline)) return
    const timer = window.setInterval(() => setNow(Date.now()), 15_000)
    return () => window.clearInterval(timer)
  }, [deadline])
  useEffect(() => {
    if (!copied) return
    const timer = window.setTimeout(() => setCopied(false), 1400)
    return () => window.clearTimeout(timer)
  }, [copied])
  const copyCommand = async () => {
    if (!command || !navigator.clipboard?.writeText) return
    try { await navigator.clipboard.writeText(command); setCopied(true) } catch { /* clipboard may be blocked; the command stays selectable */ }
  }
  useEffect(() => {
    handledShortcut.current = null
    if (!focusOnMount) return
    const frame = requestAnimationFrame(() => cardRef.current?.focus())
    return () => cancelAnimationFrame(frame)
  }, [focusOnMount, permission.id])
  const replyFromShortcut = (choice: string) => {
    if (handledShortcut.current === permission.id) return
    handledShortcut.current = permission.id
    try {
      const result = onReply(choice)
      if (typeof result === 'object' && result !== null) {
        void result.then((accepted) => { if (accepted === false && handledShortcut.current === permission.id) handledShortcut.current = null })
          .catch(() => { if (handledShortcut.current === permission.id) handledShortcut.current = null })
      } else if (result === false) handledShortcut.current = null
    } catch { handledShortcut.current = null }
  }
  const onKeyDown = (event: React.KeyboardEvent<HTMLElement>) => {
    const target = event.target instanceof HTMLElement ? event.target : null
    if (target && (target.matches('input,textarea,select,[contenteditable="true"]') || target.closest('[data-composer]'))) return
    if (event.key === 'Enter' && target === cardRef.current && shortcuts.allow) { event.preventDefault(); replyFromShortcut(shortcuts.allow) }
    if (event.key === 'Escape' && shortcuts.deny) {
      event.preventDefault()
      event.stopPropagation()
      replyFromShortcut(shortcuts.deny)
    }
  }
  const choiceClass = `permission-choice ${variant === 'companion' ? 'companion-permission-choice' : ''}`.trim()
  // An Always rule names what it covers, in the daemon's own words.
  const covers = rememberLabel ? `${rememberLabel.replace(/\.$/, '')}. ` : ''
  const from = [asker?.trim() && `Asked by ${asker.trim()}`, folder?.trim() && `in ${shortFolder(folder.trim())}`].filter(Boolean).join(', ')
  const inStep = !!step && variant === 'main'
  const stepLine = inStep ? stepParts(step!.title) : null
  const stepDiff = inStep && typeof step!.diff === 'string' && step!.diff.trim() ? step!.diff : null
  const stepSize = stepDiff ? editSize({ diff: stepDiff }) : null
  return <section ref={cardRef} tabIndex={-1} data-permission-card="" data-tour={variant === "main" ? "approval" : undefined} className={`permission-card ${variant === 'companion' ? 'companion-approval-card' : ''}${inStep ? ' in-step' : ''}`} onKeyDown={onKeyDown} aria-label="Approval requested">
    <div className="permission-icon"><ShieldAlert size={17} /></div><div className="permission-copy">
      {stepLine && <div className="permission-step-line">
        {stepLine.verb ? <><strong>{stepLine.verb}</strong> <span className={stepLine.mono ? 'mono' : undefined}>{stepLine.target}</span></> : <span>{step!.title}</span>}
        {stepSize && <span className="activity-step-size"><span className="added">+{stepSize.added}</span> <span className="removed">−{stepSize.removed}</span></span>}
        <span className="permission-step-waiting">Waiting for you</span>
      </div>}
      {stepDiff && <pre className="diff permission-step-diff" tabIndex={0} aria-label="The change waiting for approval">{stepDiff.split(/\r?\n/).map((line, index) => <span key={index} className={line.startsWith('+++') || line.startsWith('---') ? 'diff-head' : line.startsWith('@@') ? 'diff-hunk' : line.startsWith('+') ? 'diff-added' : line.startsWith('-') ? 'diff-removed' : undefined}>{line}{'\n'}</span>)}</pre>}
      <div className="permission-head">
        <strong>{formatUnknownSafe(permission.title, 'Approval requested')}</strong>
        {tool && <span className="permission-tool">{tool}</span>}
        {Number.isFinite(deadline) && <small className="permission-deadline" title={new Date(deadline).toLocaleTimeString()}>Expires {expiresIn(deadline, now)}</small>}
      </div>
      {from && <p className="permission-from" title={folder ?? undefined}>{from[0]!.toUpperCase() + from.slice(1)}</p>}
      {detail ? <p>{detail}</p> : !command && <p>{`The agent requested permission${tool ? ` to use ${tool}` : ''}.`}</p>}
      {command && <div className="permission-command"><pre><code>{command}</code></pre><button type="button" className="permission-copy-button" aria-label={copied ? 'Command copied' : 'Copy command'} title={copied ? 'Copied' : 'Copy command'} onClick={() => void copyCommand()}>{copied ? <Check size={13} /> : <Copy size={13} />}</button></div>}
      {children}
      <div className="permission-actions">
        {shortcuts.deny && <PermissionChoiceButton permission={permission} choice={shortcuts.deny} className={`${choiceClass} permission-choice-secondary`} onReply={onReply}>{permissionChoiceLabel(shortcuts.deny, kind)}<kbd>Esc</kbd></PermissionChoiceButton>}
        {!shortcuts.allow && others.map((choice) => <PermissionChoiceButton key={choice} permission={permission} choice={choice} className={choiceClass} onReply={onReply}>{permissionChoiceLabel(choice, kind)}</PermissionChoiceButton>)}
        {shortcuts.allow && <span className="permission-split">
          <PermissionChoiceButton permission={permission} choice={shortcuts.allow} className={`${choiceClass} permission-choice-primary`} onReply={onReply}>{shortcuts.allow === 'allow_once' ? 'Allow once' : permissionChoiceLabel(shortcuts.allow, kind)}<kbd>Enter</kbd></PermissionChoiceButton>
          {(rememberable || others.length > 0) && <CardMenu key={permission.id} below label="More ways to answer" title="More ways to answer" className={`${choiceClass} permission-choice-primary permission-choice-more`} icon={<ChevronDown size={14} aria-hidden="true" />}>{(close) => {
            const reply = (options?: PermissionReplyOptions) => (choice: string) => { close(); void (options ? onReply(choice, options) : onReply(choice)) }
            const item = (key: string, choice: string, label: string, hint: string | null, options?: PermissionReplyOptions) => <PermissionChoiceButton key={key} role="menuitem" permission={permission} choice={choice} className="menu-item" onReply={reply(options)}><span>{label}{hint && <small>{hint}</small>}</span></PermissionChoiceButton>
            return <>
              {others.map((choice) => item(choice, choice, permissionChoiceLabel(choice, kind), choiceHint(choice, kind)))}
              {rememberable && projectName && item('always-project', shortcuts.allow!, `Always in ${projectName}`, `${covers}For this employee, in this project only.`, { remember: true, rememberScope: 'project' })}
              {rememberable && projectName && item('always-bot', shortcuts.allow!, 'Always, in every project', `${covers}For this employee, wherever they work.`, { remember: true, rememberScope: 'bot' })}
              {rememberable && !projectName && item('always', shortcuts.allow!, 'Always allow', `${covers}For this employee, wherever they work.`, { remember: true })}
              {rememberable && <p className="card-menu-note">You can change or remove an Always rule in Settings → Approvals.</p>}
            </>
          }}</CardMenu>}
        </span>}
      </div>
    </div>
  </section>
}
