// Groups mock (owner, 14 December 2026): the data the clickable mock of groups starts from. Nothing here reaches the
// daemon; the plan is docs/research/groups-2026-12-14/README.md.

export type Employee = { id: string; name: string; role: string; photo: string; color: string; agent: string; model: string }
export type Project = { id: string; name: string }
export type Preset = { id: string; name: string; purpose: string; members: string[]; lead: string; council: boolean; icon: 'palette' | 'review' | 'research' | 'rocket' | 'blank' }

export const EMPLOYEES: Employee[] = [
  { id: 'rio', name: 'Rio', role: 'CEO', photo: 'photo-43', color: 'amber', agent: 'Claude Code', model: 'Opus 5.5' },
  { id: 'fifi', name: 'Fifi', role: 'UI designer', photo: 'photo-24', color: 'pink', agent: 'Antigravity', model: 'Gemini 3.5 Pro' },
  { id: 'grey', name: 'Grey', role: 'Research and planning', photo: 'photo-27', color: 'sky', agent: 'OpenCode', model: 'DeepSeek V4.1' },
  { id: 'ada', name: 'Ada', role: 'Backend engineer', photo: 'photo-17', color: 'violet', agent: 'Codex', model: 'GPT-5.5' },
  { id: 'mira', name: 'Mira', role: 'Data scientist', photo: 'photo-21', color: 'teal', agent: 'Claude Code', model: 'Sonnet 5.5' },
  { id: 'wu', name: 'Wu', role: 'Full-stack engineer', photo: 'photo-05', color: 'blue', agent: 'Grok Build', model: 'Grok 5' },
]

export const PROJECTS: Project[] = [
  { id: 'retinue', name: 'Retinue' },
  { id: 'website', name: 'Website' },
]

export const PRESETS: Preset[] = [
  { id: 'design', name: 'Design council', purpose: 'Review and improve screens. A council scores each change from several models; one designer makes it.', members: ['fifi', 'grey', 'wu', 'mira'], lead: 'fifi', council: true, icon: 'palette' },
  { id: 'review', name: 'Code review', purpose: 'Read pull requests and changes together. Each reviewer gives a verdict; the lead sums up.', members: ['ada', 'wu', 'grey'], lead: 'ada', council: true, icon: 'review' },
  { id: 'research', name: 'Research', purpose: 'Look things up, compare options and write the findings down.', members: ['grey', 'mira'], lead: 'grey', council: false, icon: 'research' },
  { id: 'release', name: 'Release', purpose: 'Get a version out: changelog, checks, builds and the release note.', members: ['ada', 'wu'], lead: 'ada', council: false, icon: 'rocket' },
  { id: 'blank', name: 'Blank group', purpose: 'Start empty and choose everyone yourself.', members: [], lead: '', council: false, icon: 'blank' },
]

export const byId = (id: string) => EMPLOYEES.find((employee) => employee.id === id)!

/** What a member says, by role: canned so the mock reads like a real room. */
export function replyFor(employeeId: string, _ask: string): string {
  switch (employeeId) {
    case 'fifi': return 'From the design side: the spacing between rows is uneven and the active state is too faint. I would tighten the rows to 8px, give the active row a filled background and move the counts to the right edge.'
    case 'grey': return 'I checked three peers. Two keep this to one line with details on hover, and the third hides it behind a menu nobody finds. I would follow the first two; sources are in my notes.'
    case 'wu': return 'I can build that in the sidebar component and its store in about two hours. No daemon change is needed.'
    case 'mira': return 'The numbers back it up: people open this about 40 times a day, mostly in their first hour. Making it faster to scan pays off quickly.'
    case 'ada': return 'On the backend it needs one new field on the group row and an index; the API already returns the rest.'
    default: return 'I will take this and report back.'
  }
}


/** Which hired employee a message with no mention is about, by its words. */
export function topicOwner(text: string): string | null {
  const lower = text.toLowerCase()
  if (/\b(api|backend|server|database|endpoint|migration)\b/.test(lower)) return 'ada'
  if (/\b(data|numbers|metrics|chart|usage|analytics)\b/.test(lower)) return 'mira'
  if (/\b(research|compare|peers|competitors|look up)\b/.test(lower)) return 'grey'
  if (/\b(build|implement|frontend|component|code)\b/.test(lower)) return 'wu'
  return null
}

/** The private work a member did for one request, shown when the owner opens its run. */
export function privateSteps(employeeId: string): Array<{ kind: 'read' | 'run' | 'edit' | 'think'; text: string }> {
  switch (employeeId) {
    case 'fifi': return [
      { kind: 'think', text: 'The sidebar reads as one block; the active row and the counts compete. Check the screenshots first.' },
      { kind: 'run', text: 'Took 4 screenshots (desktop and mobile, light and dark)' },
      { kind: 'read', text: 'Read ConversationsPanel.tsx and conversationsPanel.css' },
      { kind: 'edit', text: 'Edited conversationsPanel.css  +24 −9' },
    ]
    case 'grey': return [
      { kind: 'think', text: 'Find how three peers show the same list; read their source, not their marketing.' },
      { kind: 'run', text: 'Searched 3 repositories' },
      { kind: 'read', text: 'Read 6 files across them' },
    ]
    case 'mira': return [
      { kind: 'think', text: 'Which numbers answer this: daily opens, and when in the day they happen.' },
      { kind: 'run', text: 'Queried 30 days of usage events (read-only)' },
      { kind: 'read', text: 'Read the dashboard notes from last week' },
    ]
    case 'ada': return [
      { kind: 'read', text: 'Read storage/groups.rs and the migration list' },
      { kind: 'think', text: 'One column and an index; no new RPC needed.' },
    ]
    default: return [
      { kind: 'read', text: 'Read the group thread and the files it names' },
      { kind: 'think', text: 'Answer in one paragraph with what it would take.' },
    ]
  }
}
