// The clickable mock of groups (owner, 14 December 2026). Preview only: it runs on its own page
// (/groups-mock.html), keeps everything in memory and never calls the daemon. It follows the plan in
// docs/research/groups-2026-12-14/README.md: a message with no mention goes to the group's lead; @Name wakes only that
// member; @everyone wakes every member, at most 4 at once; a council scores in parallel and one member fixes.
// It imports Lucide directly: the icon-pack shim reads the app's state, whose import graph loops back to the shim
// when this page loads it without the app's entry first.
import { useEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft, AtSign, BookOpen, Check, ChevronDown, ChevronRight, Code2, FlaskConical, FolderGit2, Gavel, Hash, ListChecks, Megaphone, Palette, Pencil, Play, Plus, Rocket, Search, Square, Star, Terminal, UserPlus, Users, X } from 'lucide-react-original'
import { PROFILE_PHOTOS } from '../../blob/photos'
import retinueTileDark from '../../assets/brand/retinue-tile-dark.png'
import retinueTileLight from '../../assets/brand/retinue-tile-light.png'
import { agentColorHex } from '../../ui/agentColor'
import { EMPLOYEES, PRESETS, PROJECTS, byId, privateSteps, replyFor, topicOwner, type Employee, type Preset } from './data'

type RunState = 'queued' | 'working' | 'done' | 'pass' | 'stopped' | 'unavailable'
type Run = { employee: string; state: RunState; startedAt?: number; endedAt?: number }
type Verdict = { employee: string; state: 'working' | 'scored' | 'unavailable'; score?: number; verdict?: 'keep' | 'improve' | 'revert'; reason?: string }
type Round = { n: number; verdicts: Verdict[]; change?: { files: string[]; added: number; removed: number; state: 'working' | 'done' }; before: number; after?: number }
type Council = { id: string; task: string; reviewers: string[]; doer: string; maxRounds: number; target: number; rounds: Round[]; state: 'running' | 'target' | 'max' | 'stopped' }
type Item =
  | { id: string; kind: 'owner'; text: string; at: number }
  | { id: string; kind: 'system'; text: string }
  | { id: string; kind: 'reply'; employee: string; text: string; replyTo?: string; lead?: boolean }
  | { id: string; kind: 'fold'; label: string; doneLabel?: string; runs: Run[]; open: boolean }
  | { id: string; kind: 'handoff'; from: string; to: string }
  | { id: string; kind: 'suggest'; employee: string; state: 'open' | 'added' | 'dismissed' }
  | { id: string; kind: 'notice'; text: string; tone: 'warning' | 'info' }
  | { id: string; kind: 'council'; council: Council }
type Group = { id: string; name: string; preset: string; project: string; members: string[]; lead: string; items: Item[]; unread: number }

let serial = 0
const nextId = () => `m${++serial}`
const now = () => Date.now()

const PRESET_ICON = { palette: Palette, review: Code2, research: FlaskConical, rocket: Rocket, blank: Hash } as const

function initialGroups(scenario: string): Group[] {
  const design: Group = {
    id: 'g-design', name: 'Design', preset: 'design', project: 'retinue', members: ['fifi', 'grey', 'wu', 'mira'], lead: scenario === 'no-lead' ? '' : 'fifi', unread: 0,
    items: [
      { id: nextId(), kind: 'system', text: 'You created Design from the Design council preset. It works in Retinue.' },
      { id: nextId(), kind: 'owner', text: 'The conversation list feels crowded. What would you change first?', at: now() - 3_600_000 },
      { id: nextId(), kind: 'reply', employee: 'fifi', lead: true, text: 'The rows are too tall for what they hold, and the unread and working marks sit in different places. I would make every row one line with the marks on the right, then run a council on it.' },
    ],
  }
  const release: Group = { id: 'g-release', name: 'Release', preset: 'release', project: 'retinue', members: ['ada', 'wu'], lead: 'ada', unread: 2, items: [
    { id: nextId(), kind: 'system', text: 'You created Release from the Release preset. It works in Retinue.' },
    { id: nextId(), kind: 'reply', employee: 'ada', lead: true, text: 'The beta.25 build is green on Windows and Linux. The release note is ready for you to read.' },
  ] }
  const site: Group = { id: 'g-site', name: 'Launch page', preset: 'design', project: 'website', members: ['fifi', 'grey'], lead: 'fifi', unread: 0, items: [
    { id: nextId(), kind: 'system', text: 'You created Launch page from the Design council preset. It works in Website.' },
  ] }
  return [design, release, site]
}

function Face({ id, size = 24, ring }: { id: string; size?: number; ring?: boolean }) {
  const employee = byId(id)
  return <span className={`gm-face${ring ? ' ring' : ''}`} style={{ width: size, height: size }}>
    <img src={PROFILE_PHOTOS.find((photo) => photo.id === employee.photo)?.url} alt="" width={size} height={size} style={{ background: agentColorHex(employee.color) }} />
  </span>
}

/** An employee row as the real sidebar draws it (`bot-row team-row`, the photo in `profile-photo-mark`). */
function BotRow({ employee, preview, time }: { employee: Employee; preview: string; time?: string }) {
  return <button type="button" className="bot-row team-row" aria-label={`${employee.name}, ${employee.role}`}>
    <span className="team-row-avatar"><span className="profile-photo-mark" role="img" aria-label={employee.name} style={{ width: 40, height: 40 }}><span className="profile-photo-clip"><img alt="" draggable={false} src={PROFILE_PHOTOS.find((photo) => photo.id === employee.photo)?.url} /></span></span></span>
    <span className="bot-row-copy">
      <span className="bot-row-line"><span className="team-row-name">{employee.id === 'rio' && <Star size={11} className="gm-ceo-star" aria-label="CEO" />}<strong>{employee.name}</strong>{employee.id === 'rio' && <span className="role-chip">CEO</span>}</span>{time && <time>{time}</time>}</span>
      <span className="bot-row-line"><span className="bot-row-preview">{preview}</span></span>
    </span>
  </button>
}

/** A group's mark in the sidebar: its first members' faces, overlapped, in the avatar's square. */
function GroupMark({ members }: { members: string[] }) {
  return <span className="gm-group-mark" aria-hidden="true">{members.slice(0, 3).map((id) => <Face key={id} id={id} size={22} ring />)}</span>
}

function Faces({ ids, lead, max = 4 }: { ids: string[]; lead?: string; max?: number }) {
  return <span className="gm-faces">{ids.slice(0, max).map((id) => <span key={id} className="gm-faces-item"><Face id={id} size={20} ring />{id === lead && <Star className="gm-lead-star" size={9} aria-label="Lead" />}</span>)}{ids.length > max && <span className="gm-faces-more">+{ids.length - max}</span>}</span>
}

/** Who a message goes to, from its mentions: the chip under the composer and the dispatch both read this. */
function audience(text: string, group: Group): { kind: 'lead' | 'mention' | 'everyone' | 'nolead'; ids: string[]; strangers: string[]; unknown: string[] } {
  if (/@everyone\b/i.test(text)) return { kind: 'everyone', ids: group.members, strangers: [], unknown: [] }
  const named = [...text.matchAll(/@([A-Za-z]+)/g)].map((match) => match[1]!.toLowerCase())
  const ids: string[] = []
  const strangers: string[] = []
  const unknown: string[] = []
  for (const name of named) {
    const employee = EMPLOYEES.find((item) => item.name.toLowerCase() === name)
    if (!employee) unknown.push(name)
    else if (group.members.includes(employee.id)) { if (!ids.includes(employee.id)) ids.push(employee.id) }
    else strangers.push(employee.id)
  }
  if (ids.length > 0 || strangers.length > 0 || unknown.length > 0) return { kind: 'mention', ids, strangers, unknown }
  return group.lead ? { kind: 'lead', ids: [group.lead], strangers: [], unknown: [] } : { kind: 'nolead', ids: [], strangers: [], unknown: [] }
}

export function GroupsMock() {
  const params = new URLSearchParams(location.search)
  const scenario = params.get('scenario') ?? 'default'
  const [groups, setGroups] = useState<Group[]>(() => initialGroups(scenario))
  const [activeId, setActiveId] = useState('g-design')
  const [composer, setComposer] = useState('')
  const [creating, setCreating] = useState(params.has('new'))
  const [councilOpen, setCouncilOpen] = useState(params.has('council'))
  const [membersOpen, setMembersOpen] = useState(false)
  const [opened, setOpened] = useState<{ employee: string; ask: string } | null>(null)
  const [switcher, setSwitcher] = useState(false)
  const [newMenu, setNewMenu] = useState(false)
  const downProvider = scenario === 'reviewer-down' ? 'grey' : null
  const timers = useRef<number[]>([])
  useEffect(() => () => { timers.current.forEach((timer) => window.clearTimeout(timer)) }, [])
  const later = (ms: number, run: () => void) => { timers.current.push(window.setTimeout(run, ms)) }
  const group = groups.find((item) => item.id === activeId)!
  const listRef = useRef<HTMLDivElement>(null)
  // Follow new content while the owner is at the bottom; leave them where they are when they scrolled up to read.
  const pinned = useRef(true)
  useEffect(() => { const list = listRef.current; if (list && pinned.current) list.scrollTo({ top: list.scrollHeight, behavior: 'smooth' }) }, [group.items, activeId])
  useEffect(() => { pinned.current = true }, [activeId])

  const update = (groupId: string, change: (group: Group) => Group) => setGroups((current) => current.map((item) => item.id === groupId ? change(item) : item))
  const push = (groupId: string, ...items: Item[]) => update(groupId, (item) => ({ ...item, items: [...item.items, ...items], unread: item.id === activeId ? 0 : item.unread + items.length }))
  const patchItem = (groupId: string, itemId: string, change: (item: Item) => Item) => update(groupId, (item) => ({ ...item, items: item.items.map((entry) => entry.id === itemId ? change(entry) : entry) }))
  const setRun = (groupId: string, foldId: string, employee: string, state: RunState) => patchItem(groupId, foldId, (item) => item.kind === 'fold' ? { ...item, runs: item.runs.map((run) => run.employee === employee ? { ...run, state, startedAt: state === 'working' ? now() : run.startedAt, endedAt: ['done', 'pass', 'stopped', 'unavailable'].includes(state) ? now() : run.endedAt } : run) } : item)

  /** One member answers: its run goes working, then done, and its reply lands in the thread. */
  const answer = (groupId: string, foldId: string, employee: string, ask: string, delay: number, options: { pass?: boolean; lead?: boolean; replyTo?: string } = {}) => {
    later(delay, () => setRun(groupId, foldId, employee, 'working'))
    later(delay + 1400 + Math.random() * 1600, () => {
      if (options.pass) { setRun(groupId, foldId, employee, 'pass'); return }
      setRun(groupId, foldId, employee, 'done')
      push(groupId, { id: nextId(), kind: 'reply', employee, text: replyFor(employee, ask), replyTo: options.replyTo, lead: options.lead })
    })
  }

  const send = () => {
    const text = composer.trim()
    if (!text) return
    const target = audience(text, group)
    const ownerItem: Item = { id: nextId(), kind: 'owner', text, at: now() }
    setComposer('')
    push(group.id, ownerItem)
    const excerpt = text.length > 48 ? `${text.slice(0, 48)}…` : text
    if (target.kind === 'nolead') {
      push(group.id, { id: nextId(), kind: 'notice', tone: 'warning', text: 'This group has no lead, so nobody picked this up. Choose a lead, or @mention someone.' })
      return
    }
    for (const id of target.strangers) push(group.id, { id: nextId(), kind: 'suggest', employee: id, state: 'open' })
    for (const name of target.unknown) push(group.id, { id: nextId(), kind: 'notice', tone: 'info', text: `No employee is named ${name[0]!.toUpperCase()}${name.slice(1)}.` })
    if (target.kind === 'everyone') {
      const foldId = nextId()
      push(group.id, { id: foldId, kind: 'fold', label: `Answers from ${target.ids.length} employees`, open: true, runs: target.ids.map((employee) => ({ employee, state: 'queued' })) })
      // At most 4 at once; the one with least to add passes, as a real member would on a broad question.
      target.ids.forEach((employee, index) => answer(group.id, foldId, employee, text, 300 + Math.floor(index / 4) * 3200 + index * 250, { pass: index === target.ids.length - 1 && target.ids.length > 2, replyTo: excerpt }))
      return
    }
    if (target.kind === 'mention') {
      if (target.ids.length === 0) return
      const foldId = nextId()
      push(group.id, { id: foldId, kind: 'fold', label: `Asked ${target.ids.map((id) => byId(id).name).join(' and ')}`, open: true, runs: target.ids.map((employee) => ({ employee, state: 'queued' })) })
      target.ids.forEach((employee, index) => answer(group.id, foldId, employee, text, 300 + index * 200, { replyTo: target.ids.length > 1 ? excerpt : undefined }))
      return
    }
    // No mention: the lead reads it and answers, hands it to the member it belongs to, or suggests someone.
    const lead = group.lead
    const owner = topicOwner(text)
    const foldId = nextId()
    push(group.id, { id: foldId, kind: 'fold', label: `${byId(lead).name} (lead) is reading this`, doneLabel: `${byId(lead).name} (lead) read this`, open: false, runs: [{ employee: lead, state: 'queued' }] })
    later(300, () => setRun(group.id, foldId, lead, 'working'))
    later(2000, () => {
      setRun(group.id, foldId, lead, 'done')
      if (owner && owner !== lead && group.members.includes(owner)) {
        const handFold = nextId()
        push(group.id, { id: nextId(), kind: 'handoff', from: lead, to: owner }, { id: handFold, kind: 'fold', label: `Asked ${byId(owner).name}`, open: false, runs: [{ employee: owner, state: 'queued' }] })
        answer(group.id, handFold, owner, text, 400)
      } else if (owner && owner !== lead) {
        push(group.id, { id: nextId(), kind: 'reply', employee: lead, lead: true, text: `This one is for ${byId(owner).name}, who isn't in this group. Want me to bring them in?` }, { id: nextId(), kind: 'suggest', employee: owner, state: 'open' })
      } else {
        push(group.id, { id: nextId(), kind: 'reply', employee: lead, lead: true, text: replyFor(lead, text) })
      }
    })
  }

  const addMember = (groupId: string, employee: string, suggestionId?: string) => {
    update(groupId, (item) => ({ ...item, members: item.members.includes(employee) ? item.members : [...item.members, employee] }))
    if (suggestionId) patchItem(groupId, suggestionId, (item) => item.kind === 'suggest' ? { ...item, state: 'added' } : item)
    push(groupId, { id: nextId(), kind: 'system', text: `${byId(employee).name} joined the group. They read the last 12 messages to catch up.` })
  }

  const stopRun = (foldId: string, employee: string) => setRun(group.id, foldId, employee, 'stopped')

  const startCouncil = (task: string, reviewers: string[], doer: string, maxRounds: number, target: number) => {
    const id = nextId()
    const council: Council = { id, task, reviewers, doer, maxRounds, target, rounds: [], state: 'running' }
    const groupId = group.id
    push(groupId, { id, kind: 'council', council })
    const setCouncil = (change: (council: Council) => Council) => patchItem(groupId, id, (item) => item.kind === 'council' ? { ...item, council: change(item.council) } : item)
    let score = 58 + Math.round(Math.random() * 6)
    const round = (n: number, at: number) => {
      const before = score
      later(at, () => setCouncil((value) => value.state !== 'running' ? value : ({ ...value, rounds: [...value.rounds, { n, before, verdicts: reviewers.map((employee) => ({ employee, state: 'working' })) }] })))
      const scores: number[] = []
      reviewers.forEach((employee, index) => {
        later(at + 900 + index * 600 + Math.random() * 700, () => setCouncil((value) => {
          if (value.state !== 'running') return value
          const down = employee === downProvider
          const reviewerScore = Math.max(30, Math.min(97, before + Math.round((Math.random() - 0.5) * 8)))
          if (!down) scores.push(reviewerScore)
          const verdict: Verdict = down
            ? { employee, state: 'unavailable', reason: 'OpenCode is rate-limited until 18:40. The round goes on with the others.' }
            : { employee, state: 'scored', score: reviewerScore, verdict: reviewerScore >= target ? 'keep' : 'improve', reason: reviewerReason(employee, n) }
          return { ...value, rounds: value.rounds.map((item) => item.n === n ? { ...item, verdicts: item.verdicts.map((entry) => entry.employee === employee ? verdict : entry) } : item) }
        }))
      })
      const doneScoring = at + 900 + reviewers.length * 600 + 900
      later(doneScoring, () => setCouncil((value) => {
        if (value.state !== 'running') return value
        const mean = scores.length > 0 ? Math.round(scores.reduce((sum, item) => sum + item, 0) / scores.length) : before
        if (mean >= target) return { ...value, state: 'target', rounds: value.rounds.map((item) => item.n === n ? { ...item, after: mean } : item) }
        return { ...value, rounds: value.rounds.map((item) => item.n === n ? { ...item, change: { files: changeFiles(n), added: 10 + n * 7, removed: 4 + n * 3, state: 'working' } } : item) }
      }))
      later(doneScoring + 2200, () => setCouncil((value) => {
        if (value.state !== 'running') return value
        score = Math.min(96, before + 9 + Math.round(Math.random() * 6))
        const rounds = value.rounds.map((item) => item.n === n ? { ...item, after: score, change: item.change ? { ...item.change, state: 'done' as const } : undefined } : item)
        if (n >= value.maxRounds) return { ...value, rounds, state: score >= value.target ? 'target' : 'max' }
        return { ...value, rounds }
      }))
      if (n < maxRounds) later(doneScoring + 2600, () => round(n + 1, 0))
    }
    round(1, 400)
  }

  // `?scenario=council` and `?scenario=reviewer-down` open on a council already running, for the demo menu.
  const autoStarted = useRef(false)
  useEffect(() => {
    if (autoStarted.current || (scenario !== 'council' && scenario !== 'reviewer-down')) return
    autoStarted.current = true
    startCouncil('Make the conversation list easier to scan', ['grey', 'wu', 'mira'], 'fifi', 3, 85)
  }, [])

  const stopCouncil = (itemId: string) => patchItem(group.id, itemId, (item) => item.kind === 'council' ? { ...item, council: { ...item.council, state: 'stopped' } } : item)

  const createGroup = (name: string, preset: Preset, project: string, members: string[], lead: string) => {
    const id = `g-${nextId()}`
    const fresh: Group = { id, name, preset: preset.id, project, members, lead, unread: 0, items: [{ id: nextId(), kind: 'system', text: `You created ${name} from the ${preset.name} preset. It works in ${PROJECTS.find((item) => item.id === project)!.name}, and its context stays there.` }] }
    setGroups((current) => [...current, fresh])
    setActiveId(id)
    setCreating(false)
  }

  const target = audience(composer, group)
  const mentionQuery = /(^|\s)@([A-Za-z]*)$/.exec(composer)?.[2]
  const runsUnder = (item: Group) => item.items.flatMap((entry) => entry.kind === 'fold' ? entry.runs.filter((run) => run.state === 'working' || run.state === 'queued').map((run) => run.employee) : [])

  const ceo = byId('rio')
  const team = EMPLOYEES.filter((employee) => employee.id !== 'rio')
  const memberWork = (member: string) => {
    const councils = group.items.flatMap((entry) => entry.kind === 'council' ? [entry.council] : [])
    const inCouncil = (state: 'working' | 'done') => councils.some((council) => council.rounds.some((round) => round.verdicts.some((verdict) => verdict.employee === member && (state === 'working' ? verdict.state === 'working' : verdict.state === 'scored')) || (council.doer === member && round.change?.state === state)))
    const busy = runsUnder(group).includes(member) || inCouncil('working')
    const replied = group.items.some((entry) => entry.kind === 'reply' && entry.employee === member) || inCouncil('done')
    return { busy, replied }
  }
  return <main className="app-shell convos-open gm-root">
    <aside className="sidebar" aria-label="Agents">
      <div className="sidebar-top">
        <div className="gm-switcher-wrap">
          <button type="button" className="brand-lockup gm-brand" onClick={() => setSwitcher((open) => !open)} aria-expanded={switcher} aria-haspopup="menu" title="Workspaces (planned)">
            <span className="brand-logo-stack"><img className="brand-logo theme-on-dark" src={retinueTileDark} alt="Retinue logo" /><img className="brand-logo theme-on-light" src={retinueTileLight} alt="" /></span>
            <strong>Retinue</strong><ChevronDown size={13} className="gm-brand-chevron" />
          </button>
          {switcher && <div className="gm-menu" role="menu">
            <div className="gm-menu-item current" role="menuitem"><span className="gm-workspace-mark">B</span>Basem's workspace<Check size={14} /></div>
            <div className="gm-menu-item planned" role="menuitem" aria-disabled="true"><span className="gm-workspace-mark alt">A</span>Ahmad's workspace<span className="gm-planned">Planned</span></div>
            <div className="gm-menu-sep" />
            <div className="gm-menu-item planned" role="menuitem" aria-disabled="true"><UserPlus size={14} />Invite people<span className="gm-planned">Planned</span></div>
          </div>}
        </div>
        <div className="sidebar-create-actions">
          <button type="button" className="icon-button" aria-label="Tasks" title="Tasks"><ListChecks size={16} /></button>
          <div className="more-menu-wrap">
            <button type="button" className="icon-button" aria-label="New project, employee or group" title="New" aria-haspopup="menu" aria-expanded={newMenu} onClick={() => setNewMenu((open) => !open)}><Plus size={16} /></button>
            {newMenu && <div className="gm-menu right" role="menu">
              <div className="gm-menu-item planned" role="menuitem" aria-disabled="true"><FolderGit2 size={14} />New project</div>
              <div className="gm-menu-item planned" role="menuitem" aria-disabled="true"><UserPlus size={14} />Hire an employee</div>
              <button type="button" className="gm-menu-item" role="menuitem" onClick={() => { setNewMenu(false); setCreating(true) }}><Hash size={14} />New group</button>
            </div>}
          </div>
        </div>
      </div>
      <div className="team-sidebar">
        <button type="button" className="sidebar-search" aria-label="Search"><Search size={14} /><span>Search</span><kbd>Ctrl K</kbd></button>
        <nav className="sidebar-scroll" aria-label="Employees"><div>
          <section className="team-group manager-group" aria-label="CEO"><div className="team-group-rows">
            <BotRow employee={ceo} preview="Here is the split: copy to Mira, the pricing table to Ada…" time="5:59 PM" />
          </div></section>
          <div className="sidebar-view-switch" role="group" aria-label="Sidebar view"><button type="button" className="active" aria-pressed="true">Local<small>{EMPLOYEES.length}</small></button><button type="button" aria-pressed="false">Remote<small>0</small></button></div>
          <section className="team-group" aria-label="Employees">
            <div className="team-group-head static"><span className="team-group-title"><span>Employees</span></span></div>
            <div className="team-group-rows">{team.map((employee) => <BotRow key={employee.id} employee={employee} preview={employee.role} />)}</div>
          </section>
          <button type="button" className="team-hidden-toggle">Hire an employee</button>
          <section className="team-group gm-groups" aria-label="Groups">
            <div className="team-group-head static"><span className="team-group-title"><span>Groups</span></span><span className="team-group-actions"><button type="button" className="icon-button tiny" aria-label="New group" title="New group" onClick={() => setCreating(true)}><Plus size={13} /></button></span></div>
            <div className="team-group-rows">{groups.map((item) => {
              const working = runsUnder(item)
              const last = [...item.items].reverse().find((entry) => entry.kind === 'reply' || entry.kind === 'owner')
              const preview = !last ? PROJECTS.find((project) => project.id === item.project)!.name : last.kind === 'owner' ? `You: ${last.text}` : last.kind === 'reply' ? `${byId(last.employee).name}: ${last.text}` : ''
              return <button key={item.id} type="button" className={`bot-row team-row gm-group-row${item.id === activeId ? ' selected' : ''}`} aria-label={`${item.name}, group of ${item.members.length}`} onClick={() => { setActiveId(item.id); setOpened(null); update(item.id, (value) => ({ ...value, unread: 0 })) }}>
                <span className="team-row-avatar"><GroupMark members={item.members} /></span>
                <span className="bot-row-copy">
                  <span className="bot-row-line"><span className="team-row-name"><strong>{item.name}</strong><span className="role-chip">{PROJECTS.find((project) => project.id === item.project)!.name}</span></span>{working.length > 0 ? <span className="gm-working-dot" title={`${working.length} working`}>{working.length}</span> : item.unread > 0 && item.id !== activeId ? <span className="gm-unread">{item.unread}</span> : null}</span>
                  <span className="bot-row-line"><span className="bot-row-preview">{preview}</span></span>
                </span>
              </button>
            })}</div>
          </section>
          <section className="team-group gm-people" aria-label="People">
            <div className="team-group-head static"><span className="team-group-title"><span>People</span></span><span className="gm-planned">Planned</span></div>
            <div className="gm-person-row"><span className="gm-person-avatar">A</span><span>Ahmad</span><span className="gm-dm-role">Reviewing PRs</span></div>
          </section>
        </div></nav>
      </div>
    </aside>

    <aside className="conversations-panel" aria-label={`${group.name} conversations`}>
      <div className="convo-head"><strong>Conversations</strong></div>
      <div className="convo-new-row"><div className="convo-new-split"><button type="button" className="convo-new" onClick={() => setMembersOpen(true)}><UserPlus size={14} />Members</button></div></div>
      <div className="convo-scroll">
        <section className="convo-project" aria-label={group.name}>
          <h3 className="convo-group convo-project-head"><span className="convo-project-fold"><Hash size={13} /><span className="convo-project-name">{group.name}</span></span><span className="convo-project-end"><span className="convo-project-count">{group.members.length + 1}</span></span></h3>
          <ul role="tree" className="convo-list">
            <li className="convo-item" role="treeitem" aria-selected={!opened}><div className={`convo-row main${!opened ? ' active' : ''}`}>
              <span className="convo-twisty-space" aria-hidden="true" />
              <button type="button" className="convo-open" onClick={() => setOpened(null)}><span className="convo-copy"><span className="convo-title-line"><span className="convo-title">Group thread</span></span><span className="convo-sub convo-meta"><span>{PROJECTS.find((project) => project.id === group.project)!.name}</span></span></span></button>
            </div></li>
            {group.members.map((member) => { const work = memberWork(member); const active = opened?.employee === member; return <li key={member} className="convo-item" role="treeitem" aria-selected={active}><div className={`convo-row side${active ? ' active' : ''}`}>
              <span className="convo-twisty-space" aria-hidden="true" />
              <button type="button" className="convo-open" onClick={() => setOpened({ employee: member, ask: group.name })}>
                <span className="convo-pair" aria-hidden="true"><Face id={member} size={18} /></span>
                <span className="convo-copy"><span className="convo-title-line"><span className="convo-title">{byId(member).name}{member === group.lead ? ' · lead' : ''}</span></span>
                  <span className="convo-sub convo-meta"><span>{work.busy ? 'Working' : work.replied ? 'Replied' : 'Nothing yet'}</span><span className="convo-state">{work.busy ? <span className="gm-pulse" /> : work.replied ? <Check size={12} className="gm-done" /> : null}</span></span></span>
              </button>
            </div></li> })}
          </ul>
        </section>
      </div>
    </aside>

    <section className="conversation-pane gm-pane">
    {opened ? <MemberDrawer employee={opened.employee} group={group} idle={!memberWork(opened.employee).busy && !memberWork(opened.employee).replied} onClose={() => setOpened(null)} /> : <>
    <div className="gm-main">
      <header className="gm-header">
        <div className="gm-title"><Hash size={18} /><h1>{group.name}</h1><span className="gm-tag">{PRESETS.find((item) => item.id === group.preset)?.name}</span><span className="gm-project-chip"><FolderGit2 size={12} />{PROJECTS.find((item) => item.id === group.project)?.name}</span></div>
        <div className="gm-header-actions">
          <button type="button" className="gm-members-button" onClick={() => setMembersOpen(true)} aria-label={`${group.members.length} members`}><Faces ids={group.members} lead={group.lead} /><span>{group.members.length}</span></button>
          <button type="button" className="gm-button" onClick={() => setCouncilOpen(true)} disabled={group.members.length < 3}><Gavel size={14} />Council</button>
        </div>
      </header>
      {!group.lead && <div className="gm-banner"><Star size={14} /><span>This group has no lead. A message with no @mention needs a lead to pick it up.</span><button type="button" className="gm-link" onClick={() => setMembersOpen(true)}>Choose a lead</button></div>}

      <div className="gm-thread" ref={listRef} onScroll={(event) => { const list = event.currentTarget; pinned.current = list.scrollHeight - list.scrollTop - list.clientHeight < 160 }}>
        <div className="gm-thread-inner">
          {group.items.map((item) => <ThreadItem key={item.id} item={item} group={group}
            onToggle={() => patchItem(group.id, item.id, (value) => value.kind === 'fold' ? { ...value, open: !value.open } : value)}
            onOpen={(employee) => setOpened({ employee, ask: item.kind === 'fold' ? item.label : group.name })}
            onStop={(employee) => stopRun(item.id, employee)}
            onAdd={(employee) => addMember(group.id, employee, item.id)}
            onDismiss={() => patchItem(group.id, item.id, (value) => value.kind === 'suggest' ? { ...value, state: 'dismissed' } : value)}
            onStopCouncil={() => stopCouncil(item.id)} />)}
        </div>
      </div>

      <div className="gm-composer-wrap">
        {mentionQuery !== undefined && <div className="gm-mention-menu" role="listbox">
          <button type="button" className="gm-mention-option" onClick={() => setComposer(composer.replace(/@[A-Za-z]*$/, '@everyone '))}><Megaphone size={14} /><b>@everyone</b><span className="gm-option-note">Every member of {group.name}</span></button>
          {EMPLOYEES.filter((employee) => employee.name.toLowerCase().startsWith(mentionQuery.toLowerCase())).map((employee) => {
            const member = group.members.includes(employee.id)
            return <button key={employee.id} type="button" className={`gm-mention-option${member ? '' : ' outside'}`} onClick={() => setComposer(composer.replace(/@[A-Za-z]*$/, `@${employee.name} `))}>
              <Face id={employee.id} size={18} /><b>{employee.name}</b><span className="gm-option-note">{member ? `${employee.role} · ${employee.model}` : 'Not in this group'}</span>
            </button>
          })}
        </div>}
        <div className="gm-composer">
          <textarea value={composer} onChange={(event) => setComposer(event.target.value)} placeholder={`Message #${group.name}: @ to mention, @everyone for all`} rows={2}
            onKeyDown={(event) => { if (event.key === 'Enter' && !event.shiftKey) { event.preventDefault(); send() } }} aria-label="Message the group" />
          <div className="gm-composer-row">
            <span className="gm-audience" aria-live="polite">{composer.trim() ? audienceLabel(target) : <><AtSign size={12} />A message with no mention goes to the lead</>}</span>
            <button type="button" className="gm-send" onClick={send} disabled={!composer.trim()}>Send</button>
          </div>
        </div>
      </div>
    </div>
    </>}
    </section>
    {creating && <CreateGroupDialog onClose={() => setCreating(false)} onCreate={createGroup} />}
    {councilOpen && <CouncilDialog group={group} downProvider={downProvider} onClose={() => setCouncilOpen(false)} onStart={(task, reviewers, doer, rounds, target) => { setCouncilOpen(false); startCouncil(task, reviewers, doer, rounds, target) }} />}
    {membersOpen && <MembersSheet group={group} onClose={() => setMembersOpen(false)}
      onLead={(id) => update(group.id, (value) => ({ ...value, lead: id }))}
      onRemove={(id) => update(group.id, (value) => ({ ...value, members: value.members.filter((member) => member !== id), lead: value.lead === id ? '' : value.lead }))}
      onAdd={(id) => addMember(group.id, id)} />}
    <div className="gm-mock-badge" title="A mock: nothing here reaches the daemon">Mock · Groups</div>
  </main>
}

function audienceLabel(target: ReturnType<typeof audience>) {
  if (target.kind === 'everyone') return <><Megaphone size={12} />Sends to {target.ids.length} employees, at most 4 at once</>
  if (target.kind === 'nolead') return <><Star size={12} />No lead: nobody will pick this up</>
  if (target.kind === 'lead') return <><Star size={12} />Goes to {byId(target.ids[0]!).name}, the lead</>
  const parts: string[] = []
  if (target.ids.length > 0) parts.push(`Sends to ${target.ids.map((id) => byId(id).name).join(' and ')}`)
  if (target.strangers.length > 0) parts.push(`${target.strangers.map((id) => byId(id).name).join(', ')} not in this group`)
  if (target.unknown.length > 0) parts.push('unknown name')
  return <><AtSign size={12} />{parts.join(' · ')}</>
}

function reviewerReason(employee: string, round: number): string {
  const reasons: Record<string, string[]> = {
    fifi: ['Active row barely differs from hover.', 'Better contrast; counts still wrap on narrow widths.', 'Clean and consistent with the rest of the window.'],
    grey: ['Peers show the state on one line; ours takes two.', 'Closer to the peers now.', 'Matches the best of the three peers.'],
    wu: ['Row height varies with the badge.', 'Heights are even now.', 'No layout shift when a row starts working.'],
    mira: ['Unread rows are hard to spot at a glance.', 'Unread is clearer; the working dot is small.', 'Scanning 20 rows takes noticeably less time.'],
    ada: ['Fine from the data side.', 'Fine.', 'Fine.'],
    rio: ['Looks busy.', 'Calmer.', 'Ready.'],
  }
  const list = reasons[employee] ?? ['Reviewed.']
  return list[Math.min(round - 1, list.length - 1)]!
}

function changeFiles(round: number): string[] {
  return [['conversationsPanel.css', 'ConversationsPanel.tsx'], ['conversationsPanel.css'], ['ConversationsPanel.tsx', 'conversationRow.css']][Math.min(round - 1, 2)]!
}

function runLabel(state: RunState): string {
  return { queued: 'Waiting for a slot', working: 'Working…', done: 'Replied', pass: 'Nothing to add', stopped: 'Stopped', unavailable: 'Unavailable' }[state]
}

function ThreadItem({ item, group, onToggle, onOpen, onStop, onAdd, onDismiss, onStopCouncil }: { item: Item; group: Group; onToggle: () => void; onOpen: (employee: string) => void; onStop: (employee: string) => void; onAdd: (employee: string) => void; onDismiss: () => void; onStopCouncil: () => void }) {
  if (item.kind === 'owner') return <div className="gm-owner"><div className="gm-owner-bubble">{renderMentions(item.text)}</div></div>
  if (item.kind === 'system') return <div className="gm-system">{item.text}</div>
  if (item.kind === 'notice') return <div className={`gm-notice ${item.tone}`}>{item.text}</div>
  if (item.kind === 'handoff') return <div className="gm-handoff"><Face id={item.from} size={16} /><span><b>{byId(item.from).name}</b> handed this to <b>{byId(item.to).name}</b></span></div>
  if (item.kind === 'suggest') {
    const employee = byId(item.employee)
    if (item.state === 'dismissed') return <div className="gm-system">You kept {employee.name} out of this group.</div>
    if (item.state === 'added') return null
    return <div className="gm-suggest"><Face id={employee.id} size={28} /><div><b>{employee.name} isn't in this group yet</b><span>{employee.role} · {employee.agent} · {employee.model}</span></div><button type="button" className="gm-button primary" onClick={() => onAdd(employee.id)}><UserPlus size={14} />Add {employee.name}</button><button type="button" className="gm-button" onClick={onDismiss}>Not now</button></div>
  }
  if (item.kind === 'reply') {
    const employee = byId(item.employee)
    return <div className="gm-reply">
      <Face id={employee.id} size={30} />
      <div className="gm-reply-body">
        <div className="gm-reply-head"><b style={{ color: agentColorHex(employee.color) }}>{employee.name}</b>{item.lead && <span className="gm-lead-tag"><Star size={10} />Lead</span>}<span className="gm-reply-meta">{employee.model}</span></div>
        {item.replyTo && <div className="gm-reply-to">Replying to "{item.replyTo}"</div>}
        <p>{item.text}</p>
        <button type="button" className="gm-link small" onClick={() => onOpen(employee.id)}><BookOpen size={12} />See how {employee.name} worked</button>
      </div>
    </div>
  }
  if (item.kind === 'fold') {
    const live = item.runs.filter((run) => run.state === 'working' || run.state === 'queued').length
    return <div className="gm-fold">
      <button type="button" className="gm-fold-head" onClick={onToggle} aria-expanded={item.open}>
        <span className="gm-fold-faces">{item.runs.slice(0, 4).map((run) => <Face key={run.employee} id={run.employee} size={16} ring />)}</span>
        <span>{live === 0 && item.doneLabel ? item.doneLabel : item.label}</span>
        <span className="gm-fold-state">{live > 0 ? `${live} working` : 'Done'}</span>
        {item.open ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
      </button>
      {item.open && <div className="gm-fold-rows">{item.runs.map((run) => <div key={run.employee} className={`gm-run ${run.state}`}>
        <Face id={run.employee} size={18} /><b>{byId(run.employee).name}</b>
        <span className="gm-run-state">{run.state === 'working' && <span className="gm-pulse" />}{runLabel(run.state)}</span>
        <span className="gm-run-model">{byId(run.employee).model}</span>
        {run.state === 'working' && <button type="button" className="gm-icon-button" onClick={() => onStop(run.employee)} aria-label={`Stop ${byId(run.employee).name}`}><Square size={11} /></button>}
        <button type="button" className="gm-link small" onClick={() => onOpen(run.employee)}>Open</button>
      </div>)}</div>}
    </div>
  }
  return <CouncilCard council={item.council} group={group} onStop={onStopCouncil} onOpen={onOpen} />
}

function renderMentions(text: string) {
  return text.split(/(@[A-Za-z]+)/g).map((part, index) => part.startsWith('@') ? <span key={index} className="gm-mention">{part}</span> : <span key={index}>{part}</span>)
}

function CouncilCard({ council, group, onStop, onOpen }: { council: Council; group: Group; onStop: () => void; onOpen: (employee: string) => void }) {
  const first = council.rounds[0]?.before
  const last = [...council.rounds].reverse().find((round) => round.after !== undefined)?.after
  const current = council.rounds.at(-1)
  const status = council.state === 'running' ? `Round ${current?.n ?? 1} of ${council.maxRounds}` : council.state === 'target' ? 'Target reached' : council.state === 'max' ? `${council.maxRounds} rounds done, target not reached` : 'Stopped by you'
  return <section className={`gm-council ${council.state}`} aria-label="Council">
    <header className="gm-council-head">
      <Gavel size={16} />
      <div><b>Council</b><span>{council.task}</span></div>
      <span className="gm-council-status">{status}</span>
      {council.state === 'running' && <button type="button" className="gm-button" onClick={onStop}><Square size={12} />Stop</button>}
    </header>
    {first !== undefined && <div className="gm-score-line"><span className="gm-score">{first}</span><span className="gm-arrow">→</span><span className={`gm-score${last !== undefined ? ' after' : ''}`}>{last ?? '…'}</span><span className="gm-score-note">mean of the scored verdicts, out of 100 · target {council.target}</span></div>}
    {council.rounds.map((round) => <div key={round.n} className="gm-round">
      <div className="gm-round-divider"><span>Round {round.n}</span></div>
      <div className="gm-verdicts">{round.verdicts.map((verdict) => <button type="button" key={verdict.employee} className={`gm-verdict ${verdict.state}`} onClick={() => onOpen(verdict.employee)}>
        <div className="gm-verdict-head"><Face id={verdict.employee} size={18} /><b>{byId(verdict.employee).name}</b><span className="gm-run-model">{byId(verdict.employee).model}</span></div>
        {verdict.state === 'working' && <span className="gm-run-state"><span className="gm-pulse" />Scoring…</span>}
        {verdict.state === 'unavailable' && <span className="gm-verdict-reason">{verdict.reason}</span>}
        {verdict.state === 'scored' && <><span className={`gm-verdict-score ${verdict.verdict}`}>{verdict.score}<small>{verdict.verdict === 'keep' ? 'Keep' : 'Improve'}</small></span><span className="gm-verdict-reason">{verdict.reason}</span></>}
      </button>)}</div>
      {round.change && <div className={`gm-change ${round.change.state}`}>
        <Face id={council.doer} size={18} /><span><b>{byId(council.doer).name}</b> {round.change.state === 'working' ? 'is making the change…' : 'changed'} {round.change.files.join(', ')}</span>
        <span className="gm-diff"><span className="add">+{round.change.added}</span><span className="del">−{round.change.removed}</span></span>
        {round.after !== undefined && <span className="gm-round-score">{round.before} → {round.after}</span>}
      </div>}
    </div>)}
    {council.state === 'target' && <div className="gm-council-end"><Check size={15} /><span>The council keeps the change: {first} → {last} over {council.rounds.length} {council.rounds.length === 1 ? 'round' : 'rounds'}. The work is in its own task copy.</span><button type="button" className="gm-button primary">Review and merge into {PROJECTS.find((item) => item.id === group.project)?.name}</button></div>}
    {council.state === 'max' && <div className="gm-council-end warn"><span>Stopped after {council.maxRounds} rounds at {last}. Run more rounds, or merge what is there.</span><button type="button" className="gm-button">Run 2 more rounds</button></div>}
  </section>
}

function MemberDrawer({ employee, group, idle, onClose }: { employee: string; group: Group; idle?: boolean; onClose: () => void }) {
  const person = byId(employee)
  const steps = privateSteps(employee)
  const icon = { read: BookOpen, run: Terminal, edit: Pencil, think: FlaskConical } as const
  return <div className="gm-drawer" role="dialog" aria-label={`${person.name}'s work`}>
    <header className="gm-drawer-head">
      <button type="button" className="gm-icon-button" onClick={onClose} aria-label="Back to the group"><ArrowLeft size={15} /></button>
      <Face id={employee} size={26} />
      <div><b>{person.name}</b><span>{person.agent} · {person.model}</span></div>
      <span className="gm-lineage"><Hash size={11} />Working for {group.name}</span>
      <button type="button" className="gm-icon-button" onClick={onClose} aria-label="Close"><X size={15} /></button>
    </header>
    <p className="gm-drawer-note">{person.name}'s own conversation for this group. Its steps and thinking stay here; only the final reply goes to #{group.name}. It is listed under the group in the Conversations column.</p>
    {idle ? <p className="gm-drawer-idle">{person.name} hasn't been asked anything in #{group.name} yet. An @mention, @everyone or the lead wakes them.</p> : <>
    <ol className="gm-steps">{steps.map((step, index) => { const Icon = icon[step.kind]; return <li key={index} className={step.kind}><Icon size={13} /><span>{step.text}</span></li> })}</ol>
    <div className="gm-drawer-reply"><b>Reply posted to the group</b><p>{replyFor(employee, group.name)}</p></div>
    </>}
  </div>
}

function CreateGroupDialog({ onClose, onCreate }: { onClose: () => void; onCreate: (name: string, preset: Preset, project: string, members: string[], lead: string) => void }) {
  const [preset, setPreset] = useState<Preset>(PRESETS[0]!)
  const [name, setName] = useState('Design')
  const [project, setProject] = useState('retinue')
  const [members, setMembers] = useState<string[]>(PRESETS[0]!.members)
  const [lead, setLead] = useState(PRESETS[0]!.lead)
  const pick = (next: Preset) => { setPreset(next); setName(next.id === 'blank' ? '' : next.name.replace(' council', '')); setMembers(next.members); setLead(next.lead) }
  const toggle = (id: string) => setMembers((current) => { const next = current.includes(id) ? current.filter((item) => item !== id) : [...current, id]; if (!next.includes(lead)) setLead(next[0] ?? ''); return next })
  return <div className="gm-overlay" role="dialog" aria-label="New group">
    <div className="gm-dialog wide">
      <header className="gm-dialog-head"><h2>New group</h2><button type="button" className="gm-icon-button" onClick={onClose} aria-label="Close"><X size={15} /></button></header>
      <div className="gm-presets">{PRESETS.map((item) => { const Icon = PRESET_ICON[item.icon]; return <button type="button" key={item.id} className={`gm-preset${item.id === preset.id ? ' selected' : ''}`} onClick={() => pick(item)}>
        <Icon size={18} /><b>{item.name}</b><span>{item.purpose}</span>{item.members.length > 0 && <Faces ids={item.members} lead={item.lead} />}
      </button> })}</div>
      <div className="gm-form-grid">
        <label className="gm-field"><span>Name</span><input value={name} onChange={(event) => setName(event.target.value)} placeholder="Design" /></label>
        <label className="gm-field"><span>Project</span><select value={project} onChange={(event) => setProject(event.target.value)}>{PROJECTS.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}</select><small>The group works only in this project. Its messages never reach another one.</small></label>
      </div>
      <div className="gm-field"><span>Members</span>
        <div className="gm-member-picker">{EMPLOYEES.map((employee) => {
          const on = members.includes(employee.id)
          return <div key={employee.id} className={`gm-pick-row${on ? ' on' : ''}`}>
            <button type="button" className="gm-pick-main" onClick={() => toggle(employee.id)} aria-pressed={on}>
              <span className={`gm-check${on ? ' on' : ''}`}>{on && <Check size={11} />}</span><Face id={employee.id} size={24} /><b>{employee.name}</b><span>{employee.role}</span><span className="gm-run-model">{employee.agent} · {employee.model}</span>
            </button>
            {on && <button type="button" className={`gm-lead-pick${lead === employee.id ? ' on' : ''}`} onClick={() => setLead(employee.id)} aria-pressed={lead === employee.id}><Star size={12} />{lead === employee.id ? 'Lead' : 'Make lead'}</button>}
          </div>
        })}</div>
        <small>The lead answers a message that mentions nobody: it replies, hands it to the right member, or suggests someone.</small>
      </div>
      <footer className="gm-dialog-foot"><button type="button" className="gm-button" onClick={onClose}>Cancel</button><button type="button" className="gm-button primary" disabled={!name.trim() || members.length === 0 || !lead} onClick={() => onCreate(name.trim(), preset, project, members, lead)}><Users size={14} />Create group</button></footer>
    </div>
  </div>
}

function CouncilDialog({ group, downProvider, onClose, onStart }: { group: Group; downProvider: string | null; onClose: () => void; onStart: (task: string, reviewers: string[], doer: string, rounds: number, target: number) => void }) {
  const [task, setTask] = useState('Make the conversation list easier to scan')
  const [doer, setDoer] = useState(group.lead || group.members[0]!)
  const [reviewers, setReviewers] = useState<string[]>(group.members.filter((id) => id !== (group.lead || group.members[0])))
  const [rounds, setRounds] = useState(3)
  const [target, setTarget] = useState(85)
  const sharedModel = useMemo(() => { const seen = new Map<string, string>(); for (const id of reviewers) { const model = byId(id).model; if (seen.has(model)) return [seen.get(model)!, id]; seen.set(model, id) } return null }, [reviewers])
  const toggle = (id: string) => setReviewers((current) => current.includes(id) ? current.filter((item) => item !== id) : [...current, id])
  return <div className="gm-overlay" role="dialog" aria-label="Start a council">
    <div className="gm-dialog">
      <header className="gm-dialog-head"><h2><Gavel size={16} />Start a council</h2><button type="button" className="gm-icon-button" onClick={onClose} aria-label="Close"><X size={15} /></button></header>
      <label className="gm-field"><span>What should get better</span><input value={task} onChange={(event) => setTask(event.target.value)} /></label>
      <div className="gm-field"><span>Reviewers score each round, at the same time, without seeing each other</span>
        <div className="gm-member-picker">{group.members.filter((id) => id !== doer).map((id) => { const employee = byId(id); const on = reviewers.includes(id); return <button type="button" key={id} className={`gm-pick-main${on ? ' on' : ''}`} onClick={() => toggle(id)} aria-pressed={on}>
          <span className={`gm-check${on ? ' on' : ''}`}>{on && <Check size={11} />}</span><Face id={id} size={22} /><b>{employee.name}</b><span className="gm-run-model">{employee.agent} · {employee.model}</span>{id === downProvider && <span className="gm-warn-tag">Rate-limited</span>}
        </button> })}</div>
        {sharedModel && <small className="gm-warn">{byId(sharedModel[0]!).name} and {byId(sharedModel[1]!).name} run the same model, so their scores count for less. A council is strongest with different models.</small>}
      </div>
      <div className="gm-form-grid three">
        <label className="gm-field"><span>Makes the change</span><select value={doer} onChange={(event) => { setDoer(event.target.value); setReviewers((current) => current.filter((id) => id !== event.target.value)) }}>{group.members.map((id) => <option key={id} value={id}>{byId(id).name}</option>)}</select></label>
        <label className="gm-field"><span>Rounds, at most</span><input type="number" min={1} max={10} value={rounds} onChange={(event) => setRounds(Math.max(1, Math.min(10, Number(event.target.value) || 1)))} /></label>
        <label className="gm-field"><span>Stop at score</span><input type="number" min={50} max={100} value={target} onChange={(event) => setTarget(Math.max(50, Math.min(100, Number(event.target.value) || 85)))} /></label>
      </div>
      <p className="gm-cost">Up to {rounds * (reviewers.length + 1)} turns: {reviewers.length} reviews and 1 change per round. It stops early at score {target}, or when a round no longer improves.</p>
      <footer className="gm-dialog-foot"><button type="button" className="gm-button" onClick={onClose}>Cancel</button><button type="button" className="gm-button primary" disabled={reviewers.length < 2 || !task.trim()} onClick={() => onStart(task.trim(), reviewers, doer, rounds, target)}><Play size={14} />Start council</button></footer>
    </div>
  </div>
}

function MembersSheet({ group, onClose, onLead, onRemove, onAdd }: { group: Group; onClose: () => void; onLead: (id: string) => void; onRemove: (id: string) => void; onAdd: (id: string) => void }) {
  const others = EMPLOYEES.filter((employee) => !group.members.includes(employee.id))
  return <div className="gm-overlay" role="dialog" aria-label="Members">
    <div className="gm-dialog">
      <header className="gm-dialog-head"><h2>Members of #{group.name}</h2><button type="button" className="gm-icon-button" onClick={onClose} aria-label="Close"><X size={15} /></button></header>
      <div className="gm-member-picker">{group.members.map((id) => { const employee = byId(id); return <div key={id} className="gm-pick-row on">
        <div className="gm-pick-main static"><Face id={id} size={24} /><b>{employee.name}</b><span>{employee.role}</span><span className="gm-run-model">{employee.agent} · {employee.model}</span></div>
        <button type="button" className={`gm-lead-pick${group.lead === id ? ' on' : ''}`} onClick={() => onLead(id)} aria-pressed={group.lead === id}><Star size={12} />{group.lead === id ? 'Lead' : 'Make lead'}</button>
        <button type="button" className="gm-icon-button" onClick={() => onRemove(id)} aria-label={`Remove ${employee.name}`}><X size={13} /></button>
      </div> })}</div>
      {others.length > 0 && <div className="gm-field"><span>Add someone you've hired</span><div className="gm-add-row">{others.map((employee) => <button type="button" key={employee.id} className="gm-add-chip" onClick={() => onAdd(employee.id)}><Face id={employee.id} size={18} />{employee.name}<Plus size={12} /></button>)}</div></div>}
      <footer className="gm-dialog-foot"><button type="button" className="gm-button primary" onClick={onClose}>Done</button></footer>
    </div>
  </div>
}
