// What a blob actually did during a turn: one quiet summary line under the
// reply that opens into each step, and each step opens into its details
// (command and output, tool input and result, search query, file and diff).
// Shown only when Settings → Chat → "Agent activity" is on.
import { lastSentence, thoughtLabel, type TurnThought } from './thinking'
import { Children, lazy, Suspense, useEffect, useRef, useState, type ReactNode } from 'react'
import { Brain, ChevronDown, ChevronRight, FileText, Globe, Image as ImageIcon, ShieldAlert, Terminal, Wrench, Bot, FilePen, SquareTerminal } from 'lucide-react'
import type { JsonRecord, Session } from '../types'
import { activityCategory, activityClauses, activityInput, activitySummary, activityToolName, subagentOutput, type ActivityGroup, type ConversationItem } from './conversation'
import { omittedToolDetail } from './sessionPaging'
import { editSize, formatStepTime, stepMillis, stepParts } from './stepLine'
import { rpc } from '../tauri'
import { TAIL_LINES, lastLine, maskSecrets, outputStreaming, tailOf, useActivityProvider } from './liveOutput'
import './ActivityDetails.css'
import { WorkingMark } from './WorkingMark'
import type { TurnActivity } from './turnIndicators'
import type { DoingKind } from './doingNow'
import { useThemePacks } from './themePacks'
import { reasoningIndicatorFor, useIndicatorClock } from './turnIndicators'
import './designmeScope.css'
import './turnIndicators.css'

const ThinkingStates = lazy(() => import('./kits/designme/thinking-states/ThinkingStates').then((module) => ({ default: module.ThinkingStates })))

const TEAM_TOOLS: Record<string, string> = {
  list_blobs: 'Checked the team',
  list_conversations: 'Looked up side conversations',
  message_blob: 'Messaged a teammate',
  list_skills: 'Checked the skills',
  read_skill_file: 'Read a skill file',
  // Retinue's own tools read as sentences (28 November 2026, after T3 Code).
  spawn_subbots: 'Started subagents',
  ask_user: 'Asked you a question',
  assign_task: 'Proposed a task',
  propose_hires: 'Proposed new hires',
  remember_about_user: 'Remembered something about you',
  list_projects: 'Checked the projects',
  create_task: 'Created a task',
}

/** A tool Retinue itself serves (its MCP server), not one of the coding agent's own. */
export function isRetinueTool(item: ConversationItem): boolean {
  const tool = String(detailOf(item).tool ?? item.activity?.title ?? '').toLowerCase()
  const name = tool.split(' · ').pop() ?? ''
  return tool.includes('retinue') || name in TEAM_TOOLS || name === 'load_skill'
}

/** The skill a `load_skill` call named, from its input (an object or JSON text). */
export function loadedSkillName(input: unknown): string | null {
  let value = input
  if (typeof value === 'string') { try { value = JSON.parse(value) } catch { return null } }
  const name = value && typeof value === 'object' ? (value as JsonRecord).name : null
  return typeof name === 'string' && name.trim() ? name.trim() : null
}

export function detailOf(item: ConversationItem): JsonRecord {
  const detail = item.activity?.detail
  if (detail && typeof detail === 'object' && !Array.isArray(detail)) return detail as JsonRecord
  // A bounded conversation read sends a settled tool row with a small preview
  // (its sentence and sub-agent identity) instead of the body; `tool.detail`
  // fetches the body when the row opens (December 2026).
  const preview = item.activity?.detailPreview
  return preview && typeof preview === 'object' && !Array.isArray(preview) ? preview as JsonRecord : {}
}

const text = (value: unknown) => typeof value === 'string' && value.trim() ? value.trim() : null
const shorten = (value: string, from: 'head' | 'tail' = 'head') => {
  const line = value.split(/[\r\n]/, 1)[0].trim().replace(/\s+/g, ' ')
  const chars = [...line]
  if (chars.length <= 80) return line
  return from === 'tail' ? `…${chars.slice(-80).join('')}` : `${chars.slice(0, 80).join('')}…`
}
const short = (value: string) => shorten(value)
/** A path keeps its file name, so it is shortened from the left. */
const shortPath = (value: string) => shorten(value, 'tail')

/** A readable name for one step. */
export function activityTitle(item: ConversationItem): string {
  const activity = item.activity ?? {}
  const detail = detailOf(item)
  const input = activityInput(item)
  const category = activityCategory(item)
  const path = text(detail.path) ?? text(activity.path) ?? text(input.file_path) ?? text(input.filePath) ?? text(input.path)
  const tool = text(detail.tool)
  const toolName = tool?.split(' · ').pop() ?? null
  const subagent = detail.subagent && typeof detail.subagent === 'object' ? detail.subagent as JsonRecord : null
  if (subagent) return `Sub-agent: ${short(text(subagent.description) ?? text(subagent.type) ?? 'working')}`
  if (toolName === 'load_skill') { const name = loadedSkillName(detail.input ?? detail.arguments); return name ? `Used skill: ${name}` : 'Used a skill' }
  if (toolName === 'message_blob') { const input = detail.input && typeof detail.input === 'object' ? detail.input as JsonRecord : {}; const who = text(input.blob); return who ? `Messaged ${short(who)}` : TEAM_TOOLS.message_blob }
  if (toolName === 'spawn_subbots') { const input = detail.input && typeof detail.input === 'object' ? detail.input as JsonRecord : {}; const many = Array.isArray(input.subbots) ? input.subbots.length : Array.isArray(input.helpers) ? input.helpers.length : 0; return many ? `Started ${many} ${many === 1 ? 'subagent' : 'subagents'}` : TEAM_TOOLS.spawn_subbots }
  if (toolName && TEAM_TOOLS[toolName]) return TEAM_TOOLS[toolName]
  const label = text(detail.label)
  const title = text(activity.title)
  const fallback = label ?? (title && ![activityToolName(item), String(activity.kind ?? '').toLowerCase(), 'tool call'].includes(title.toLowerCase()) ? title : null)
  if (category === 'command') {
    const command = text(detail.command) ?? text(input.command)
    if (command) return `Ran ${short(command)}`
    return fallback ? `Ran ${short(fallback).replace(/^Ran /, '')}` : 'Ran a command'
  }
  if (category === 'file') {
    const fileCount = Number(detail.fileCount ?? input.fileCount)
    if (Number.isFinite(fileCount) && fileCount > 1) return `Edited ${fileCount} files`
    return path ? `Edited ${shortPath(path)}` : fallback ? shortPath(fallback) : 'Edited a file'
  }
  if (category === 'read') {
    const verb = ['list', 'ls'].includes(activityToolName(item)) ? 'Listed' : 'Read'
    return path ? `${verb} ${shortPath(path)}` : fallback ? shortPath(fallback) : `${verb} a file`
  }
  if (category === 'search') {
    const url = text(detail.url) ?? text(input.url)
    if (url) { try { return `Fetched ${short(new URL(url).host)}` } catch { return 'Fetched a page' } }
    const pattern = text(detail.pattern) ?? text(detail.query) ?? text(input.pattern) ?? text(input.query)
    if (pattern) return path ? `Searched ${short(pattern)} in ${shortPath(path)}` : `Searched ${short(pattern)}`
    if (path) return `Searched ${shortPath(path)}`
    return fallback ? short(fallback) : 'Searched files or the web'
  }
  return short(text(detail.label) ?? text(activity.title) ?? toolName ?? 'Used a tool')
}

export function stateOf(item: ConversationItem) {
  const state = String(item.activity?.state ?? item.activity?.status ?? '').toLowerCase()
  const resultStatus = String(detailOf(item).resultStatus ?? '').toLowerCase()
  if (['error', 'failed', 'rejected', 'declined'].includes(state) || ['failed', 'declined'].includes(resultStatus)) return 'failed'
  if (['running', 'working', 'started', 'in_progress'].includes(state)) return 'running'
  // The turn ended while this step was still open (see `groupConversationActivity`).
  if (state === 'stopped') return 'stopped'
  return 'done'
}

function StepIcon({ item }: { item: ConversationItem }) {
  const category = activityCategory(item)
  if (stateOf(item) === 'failed') return <ShieldAlert size={13} aria-hidden="true" />
  if (category === 'file' || category === 'read') return <FileText size={13} aria-hidden="true" />
  if (category === 'search') return <Globe size={13} aria-hidden="true" />
  if (category === 'command') return <Terminal size={13} aria-hidden="true" />
  // Retinue's own tools wear its mark, never a provider logo (28 November 2026, after T3 Code).
  if (isRetinueTool(item)) return <span className="step-retinue-mark" aria-hidden="true" />
  return <Wrench size={13} aria-hidden="true" />
}

/** Command output as the coding agent reported it: the last lines while it runs, everything it kept once done. */
function OutputBlock({ value, running }: { value: string; running: boolean }) {
  const [all, setAll] = useState(false)
  const box = useRef<HTMLPreElement | null>(null)
  const tail = tailOf(value)
  const shown = all || !tail.cut ? value : tail.text
  useEffect(() => {
    const node = box.current
    if (running && node && node.scrollHeight - node.scrollTop - node.clientHeight < 48) node.scrollTop = node.scrollHeight
  }, [shown, running])
  return <div className="activity-step-block">
    <span>{running ? 'Live output' : 'Output'}{tail.cut && !all ? ` · last ${TAIL_LINES} lines` : ''}</span>
    <pre ref={box} className={running ? 'live' : undefined} tabIndex={0} aria-label={running ? 'Live command output' : 'Command output'}>{shown}</pre>
    {tail.cut && <button type="button" className="ghost-button small" onClick={() => setAll((current) => !current)}>{all ? 'Show only the end' : 'Show everything kept'}</button>}
  </div>
}

function StepDetail({ item, detail: fetched, onDiff }: { item: ConversationItem; detail?: JsonRecord; onDiff?: (path: string, content: string) => void }) {
  const detail = fetched ?? detailOf(item)
  const provider = useActivityProvider()
  const running = stateOf(item) === 'running'
  const blocks: Array<{ label: string; value: string; mono?: boolean }> = []
  let hidden = false
  const add = (label: string, value: unknown, mono = true) => {
    const content = text(value)
    if (!content) return
    const safe = maskSecrets(content)
    hidden ||= safe.masked
    blocks.push({ label, value: safe.text, mono })
  }
  add('Command', detail.command ?? activityInput(item).command)
  add('Tool', detail.tool, false)
  add('Input', detail.input)
  add('Query', detail.query, false)
  add('Pattern', detail.pattern, false)
  add('URL', detail.url)
  add('Path', detail.path)
  add('Progress', detail.progress, false)
  const output = detail.subagent ? text(subagentOutput(String(detail.output ?? ''))) : text(detail.output)
  const safeOutput = output ? maskSecrets(output) : null
  hidden ||= !!safeOutput?.masked
  add('Result', detail.result)
  add('Error', detail.error)
  add('Status', detail.resultStatus, false)
  const diff = text(detail.diff)
  const isCommand = activityCategory(item) === 'command'
  const waitingNote = running && isCommand && !output ? outputStreaming(provider).note : null
  if (!blocks.length && !diff && !safeOutput && !waitingNote) return <p className="activity-step-empty">The agent did not report details for this step.</p>
  return <div className="activity-step-detail">
    {blocks.filter((block) => ['Command', 'Tool', 'Input', 'Query', 'Pattern', 'URL', 'Path', 'Progress'].includes(block.label)).map((block) => <div key={block.label} className="activity-step-block">
      <span>{block.label}</span>
      {block.mono ? <pre>{block.value}</pre> : <p>{block.value}</p>}
    </div>)}
    {safeOutput && <OutputBlock value={safeOutput.text} running={running} />}
    {waitingNote && <p className="activity-step-note">{waitingNote}</p>}
    {blocks.filter((block) => !['Command', 'Tool', 'Input', 'Query', 'Pattern', 'URL', 'Path', 'Progress'].includes(block.label)).map((block) => <div key={block.label} className="activity-step-block">
      <span>{block.label}</span>
      {block.mono ? <pre>{block.value}</pre> : <p>{block.value}</p>}
    </div>)}
    {typeof detail.exitCode === 'number' && <small>Exit code {detail.exitCode}</small>}
    {hidden && <small className="activity-step-note">Possible keys and passwords are hidden here. The agent's full output is unchanged.</small>}
    {diff && <div className="activity-step-block"><span>Diff</span><pre className="diff">{diff}</pre>{onDiff && <button type="button" className="ghost-button small" onClick={() => onDiff(text(detail.path) ?? 'Reported change', diff)}>Open diff</button>}</div>}
  </div>
}

/** The step's title as a line: a bold verb, the target (monospace for a command, path or pattern), and an edit's size. */
function StepTitle({ item }: { item: ConversationItem }) {
  const title = activityTitle(item)
  const parts = stepParts(title)
  const size = activityCategory(item) === 'file' ? editSize(detailOf(item)) : null
  return <span className="activity-step-title" title={title}>
    {parts.verb ? <><strong className="activity-step-verb">{parts.verb}</strong> <span className={parts.mono ? 'activity-step-target mono' : 'activity-step-target'}>{parts.target}</span></> : title}
    {size && <span className="activity-step-size" aria-label={`${size.added} lines added, ${size.removed} removed`}><span className="added">+{size.added}</span> <span className="removed">−{size.removed}</span></span>}
  </span>
}

/** How long the step took, or has run so far; nothing when the agent sent no times. */
function StepTime({ item, running }: { item: ConversationItem; running: boolean }) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!running) return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [running])
  const ms = stepMillis(item.activity as JsonRecord | undefined, running, now)
  if (ms === null) return null
  // A running step counts whole seconds, so the line does not flicker through milliseconds.
  return <time className="activity-step-time" aria-label={running ? 'Running for' : 'Took'}>{running ? formatStepTime(Math.floor(ms / 1000) * 1000) : formatStepTime(ms)}</time>
}

function Step({ item, onDiff }: { item: ConversationItem; onDiff?: (path: string, content: string) => void }) {
  const [open, setOpen] = useState(false)
  const [fetched, setFetched] = useState<JsonRecord | null>(null)
  const omitted = omittedToolDetail(item)
  // A settled tool row from a bounded conversation read has a preview, not its
  // body. Opening it once fetches the body; a failed fetch stays retryable.
  useEffect(() => {
    if (!open || !omitted || fetched) return
    let current = true
    void rpc<{ detail?: JsonRecord }>('tool.detail', omitted)
      .then((result) => {
        if (!current) return
        const detail = result?.detail
        setFetched(detail && typeof detail === 'object' && !Array.isArray(detail) ? detail : {})
      })
      .catch(() => undefined)
    return () => { current = false }
  }, [open, omitted?.sessionId, omitted?.toolCallId, fetched])
  const state = stateOf(item)
  const children = item.children ?? []
  const liveOutput = typeof detailOf(item).output === 'string' ? (detailOf(item).subagent ? subagentOutput(String(detailOf(item).output)) : String(detailOf(item).output)) : ''
  return <li className={`activity-step state-${state}`}>
    <button type="button" className="activity-step-head" aria-expanded={open} onClick={() => setOpen((value) => !value)}>
      <span className="activity-step-icon"><StepIcon item={item} /></span>
      <StepTitle item={item} />
      {state === 'running' && <span className="activity-step-state">Running</span>}
      {state === 'stopped' && <span className="activity-step-state">Did not finish</span>}
      {children.length > 0 && <span className="activity-step-state">{children.length} step{children.length === 1 ? '' : 's'}</span>}
      {state === 'running' && liveOutput && <span className="activity-step-live" aria-hidden="true">{lastLine(maskSecrets(liveOutput).text)}</span>}
      {state === 'failed' && <span className="activity-step-state failed">Failed</span>}
      <StepTime item={item} running={state === 'running'} />
      {open ? <ChevronDown size={13} aria-hidden="true" /> : <ChevronRight size={13} aria-hidden="true" />}
    </button>
    {open && <StepDetail item={item} detail={fetched ?? undefined} onDiff={onDiff} />}
    {open && children.length > 0 && <ol className="activity-steps nested" aria-label="Steps this sub-agent took">{children.map((child) => <Step key={child.id} item={child} onDiff={onDiff} />)}</ol>}
  </li>
}

const CLAUSE_ICON: Record<string, typeof Wrench | undefined> = { subagents: Bot, commands: SquareTerminal, tools: Wrench, searches: Globe, files: FilePen }

function ReasoningIndicator({ session, turnId }: { session: Session; turnId: string | null | undefined }) {
  const { active } = useThemePacks()
  const trackReasoning = !!active && session.state === 'working'
  const now = useIndicatorClock(trackReasoning)
  const seconds = trackReasoning ? reasoningIndicatorFor(session, turnId, now) : null
  const fallback = <Brain size={12} aria-hidden="true" />
  if (seconds === null) return fallback
  return <Suspense fallback={fallback}><span className="reasoning-live-indicator dm-retinue" data-style="studio">
    <ThinkingStates inline current={0} seconds={seconds} mark={null} />
  </span></Suspense>
}

/** A settled turn's thinking as one line that opens to every thought, still behind Show thinking. */
function ThoughtDisclosure({ thought }: { thought: TurnThought }) {
  const [open, setOpen] = useState(false)
  const label = thoughtLabel(thought.seconds)
  return <div className={`activity-thought${open ? ' open' : ''}`}>
    <button type="button" className="activity-thought-toggle" aria-expanded={open} onClick={() => setOpen((value) => !value)} title={open ? undefined : lastSentence(thought.text) ?? undefined}>
      <Brain size={12} aria-hidden="true" />
      <span>{label}</span>
      {thought.count > 1 && <span className="activity-thought-count">· {thought.count} thoughts</span>}
      {open ? <ChevronDown size={13} aria-hidden="true" /> : <ChevronRight size={13} aria-hidden="true" />}
    </button>
    {open && <div className="activity-thought-body">{thought.texts.map((entry, index) => <p key={index}>{entry.length > 4000 ? `${entry.slice(0, 3999)}…` : entry}</p>)}</div>}
  </div>
}

/** "Ran 3 commands · used 2 tools", collapsed, under the reply it belongs to. */
export function ActivitySummaryLine({ group, onDiff, thought, live, reasoningSession }: { group: ActivityGroup; onDiff?: (path: string, content: string) => void; /** The newest thought of this turn, when the owner shows thinking. */ thought?: TurnThought | null; /** The turn is running and this is its newest group: the line is also the working line (owner, 3 December 2026), so the conversation shows one row, not two. */ live?: { label: string; step: { kind: DoingKind; label: string } | null; activity?: TurnActivity | null } | null; reasoningSession?: Session | null }) {
  const [open, setOpen] = useState(false)
  const thinking = thought ? lastSentence(thought.text) : null
  // A settled turn's thinking is its own line, "Thought for N s", not a clause (owner, 13 December 2026, after chatcn).
  const summary = group.runningTitle ? `Working · ${activitySummary(group)}` : activitySummary(group)
  // Owner, 14 November 2026: while a bot is making an image, the chat shows a placeholder where it will appear.
  const making = group.items.filter((entry) => isMakingImage(entry))
  const line = <section className={`activity-summary${group.failed ? ' has-failed' : ''}${open ? ' open' : ''}`}>
    {thought && !group.runningTitle && <ThoughtDisclosure thought={thought} />}
    {/* While the turn runs, its newest thought sits where the settled "Thought" line will be: above the working line, never
        under it (owner, 13 December 2026: "should have not showed under the loader but in the same area where thought are"). */}
    {thinking && group.runningTitle && <p className="activity-thinking is-live" title={thought!.text.slice(0, 300)}>{reasoningSession ? <ReasoningIndicator session={reasoningSession} turnId={group.turnId} /> : <Brain size={12} aria-hidden="true" />}<span>{thinking}</span></p>}
    <button type="button" className="activity-summary-toggle" aria-expanded={open} onClick={() => setOpen((value) => !value)}>
      {live ? <WorkingMark label={live.label} step={live.step} activity={live.activity ?? null} turnId={group.turnId} /> : group.runningTitle && <WorkingMark label="" timer={false} compact />}
      <span className="activity-summary-clauses" title={summary}>
        {[
          ...(!live && group.runningTitle ? [<span key="working">Working</span>] : []),
          ...activityClauses(group).map((clause) => { const Icon = CLAUSE_ICON[clause.kind]; return <span key={clause.kind} className="activity-summary-clause">{Icon && <Icon size={12} aria-hidden="true" />}{clause.text}</span> }),
          ...(group.failed > 0 ? [<span key="failed" className="activity-summary-clause is-failed">{group.failed} failed</span>] : []),
        ].flatMap((part, index) => index === 0 ? [part] : [<span key={`sep-${index}`} className="activity-summary-sep" aria-hidden="true"> · </span>, part])}
      </span>
      {open ? <ChevronDown size={13} aria-hidden="true" /> : <ChevronRight size={13} aria-hidden="true" />}
    </button>
    {open && <GroupedSteps items={group.items} onDiff={onDiff} />}
  </section>
  return making.length ? <>{line}<div className="image-making-strip">{making.map((entry) => <ImageMakingCard key={entry.id} since={String(entry.activity?.startedAt ?? entry.activity?.createdAt ?? '')} />)}</div></> : line
}

const STEP_GROUPS = [
  ['subagent', 'Sub-agents'], ['command', 'Commands'], ['read', 'Files'], ['search', 'Searches'], ['file', 'Edits'], ['tool', 'Other'],
] as const

function GroupedSteps({ items, onDiff, flat }: { items: ConversationItem[]; onDiff?: (path: string, content: string) => void; flat?: boolean }) {
  return <>{STEP_GROUPS.map(([category, label]) => {
    const steps = items.filter((item) => activityCategory(item) === category || (category === 'tool' && activityCategory(item) === 'turn'))
    return steps.length > 0 && <div className="activity-step-group" key={category}>
      <h4>{label}</h4>
      <CappedSteps className={`activity-steps${flat ? ' flat' : ''}`} label={label}>{steps.map((item) => <Step key={item.id} item={item} onDiff={onDiff} />)}</CappedSteps>
    </div>
  })}</>
}

/** How many rows of one kind show before the list scrolls (owner, 14 December 2026: "5 max and then scrolling"). */
export const STEP_ROWS_SHOWN = 5

/** A step list that shows its first five rows and scrolls the rest. Rows differ in height (a step can open), so the cap
 * is measured: the list stops where its sixth row starts, and is measured again when a row opens or the width changes. */
function CappedSteps({ className, label, children }: { className: string; label: string; children: ReactNode }) {
  const list = useRef<HTMLOListElement>(null)
  const [cap, setCap] = useState<number | null>(null)
  // Measured again when rows are added or removed; a row that opens or a width change is the ResizeObserver's to catch.
  const rowCount = Children.count(children)
  useEffect(() => {
    const element = list.current
    if (!element) return
    const measure = () => {
      const rows = element.children
      if (rows.length <= STEP_ROWS_SHOWN) { setCap(null); return }
      const top = element.getBoundingClientRect().top - element.scrollTop
      const next = Math.ceil((rows[STEP_ROWS_SHOWN] as HTMLElement).getBoundingClientRect().top - top)
      // Before layout (or in a test's DOM) every row measures 0: no cap rather than a list of height 0.
      setCap((current) => next <= 0 ? null : current === next ? current : next)
    }
    measure()
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(measure)
    observer.observe(element)
    for (const row of Array.from(element.children).slice(0, STEP_ROWS_SHOWN + 1)) observer.observe(row)
    return () => observer.disconnect()
  }, [rowCount])
  return <ol ref={list} className={`${className}${cap !== null ? ' is-capped' : ''}`} aria-label={label} tabIndex={cap !== null ? 0 : undefined} style={cap !== null ? { maxHeight: cap } : undefined}>{children}</ol>
}

/** The companion uses the same readable groups as the conversation, laid flat. */
export function ActivitySteps({ items }: { items: ConversationItem[] }) {
  return <GroupedSteps items={items} flat />
}

export function isMakingImage(entry: ConversationItem) {
  const activity = entry.activity ?? {}
  const kind = String(activity.kind ?? activity.toolKind ?? '')
  const state = String(activity.state ?? activity.status ?? '').toLowerCase()
  return (kind === 'imageGeneration' || activity.title === 'Generating an image') && ['running', 'working', 'started', 'pending', 'in_progress'].includes(state)
}

/** The image a bot is still making: a picture-shaped placeholder that breathes, with how long it has taken. */
export function ImageMakingCard({ since }: { since: string }) {
  const started = Date.parse(since)
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => { const timer = window.setInterval(() => setNow(Date.now()), 1000); return () => window.clearInterval(timer) }, [])
  const seconds = Number.isFinite(started) ? Math.max(0, Math.round((now - started) / 1000)) : null
  return <div className="image-making" role="status" aria-label="Generating an image">
    <span className="image-making-sheen" aria-hidden="true" />
    <span className="image-making-label"><ImageIcon size={15} aria-hidden="true" />Generating an image{seconds !== null ? <small>{seconds < 60 ? `${seconds}s` : `${Math.floor(seconds / 60)}m ${seconds % 60}s`}</small> : null}</span>
  </div>
}

/** With activity hidden, a turn that is making an image still shows the placeholder, and only that. */
export function ImageMakingCards({ group }: { group: ActivityGroup }) {
  const making = group.items.filter((entry) => isMakingImage(entry))
  return making.length ? <div className="image-making-strip">{making.map((entry) => <ImageMakingCard key={entry.id} since={String(entry.activity?.startedAt ?? entry.activity?.createdAt ?? '')} />)}</div> : null
}
