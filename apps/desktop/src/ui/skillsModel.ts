// The skill rows and their pure helpers. Kept out of the page so a bot's
// settings can read a row without loading the whole Skills screen.

export interface SkillRow {
  name: string
  description: string
  source: string
  sourcePath?: string | null
  enabled: boolean
  fileCount?: number
  totalBytes?: number
  disabledFor?: string[]
  nativeFor?: string[]
  /** Wave 3: a skill a bot wrote. `pending` is private to that bot until the owner approves it. */
  reviewState?: 'approved' | 'pending'
  learnedBy?: string | null
  learnedByName?: string | null
  ownerEdited?: boolean
}

/** One learned skill, as `skills.learned.list` returns it (no body: read it with `skills.get`). */
export interface LearnedSkill { name: string; description: string; reviewState: 'pending' | 'approved'; learnedBy: string; learnedByName: string | null; ownerEdited: boolean; importedAt: string; updatedAt: string; usedAt: string | null; enabled: boolean }

export interface SkillCandidate {
  source: string
  name: string
  description: string
  path: string
  status: 'new' | 'same' | 'changed'
}

const SOURCE_LABELS: Record<string, string> = { claude: 'Claude Code', codex: 'Codex', opencode: 'OpenCode', folder: 'Folder', backup: 'Backup', agent: 'Learned' }

export function sourceLabel(source: string): string {
  return SOURCE_LABELS[source] ?? source
}

export function formatBytes(bytes: number | undefined): string {
  if (typeof bytes !== 'number' || !Number.isFinite(bytes) || bytes < 0) return ''
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

export function isSkillRow(value: unknown): value is SkillRow {
  const row = value as Partial<SkillRow> | null
  return !!row && typeof row.name === 'string' && typeof row.description === 'string' && typeof row.source === 'string' && typeof row.enabled === 'boolean'
}

/** Case-insensitive match on name and description; every word must match. */
export function filterSkills(skills: readonly SkillRow[], query: string): SkillRow[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean)
  if (!words.length) return [...skills]
  return skills.filter((skill) => { const text = `${skill.name} ${skill.description}`.toLowerCase(); return words.every((word) => text.includes(word)) })
}

/** The candidates worth importing start ticked: new ones and changed ones. */
export function defaultPicks(candidates: readonly SkillCandidate[]): Set<string> {
  return new Set(candidates.filter((candidate) => candidate.status !== 'same').map(candidateKey))
}

export function candidateKey(candidate: Pick<SkillCandidate, 'source' | 'name'>): string {
  return `${candidate.source}:${candidate.name}`
}
