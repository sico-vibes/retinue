// A hire approval's notice in the CEO conversation: the new employees' faces,
// their names and the project they joined, in the shape of the created-bot chip.
// Older notices carry no agent ids, so they keep today's plain notice.
import type { Agent } from '../types'
import { agentLook } from '../blob/look'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentColorHex } from './agentColor'
import { usePeerIdentity } from './peerIdentity'

type HireMeta = { agentIds?: unknown; names?: unknown; projectName?: unknown }

function stringList(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string' && !!item.trim()) : []
}

/** One mini face, drawn as `MiniBlob` draws it in `TeamMessages`. */
function MiniFace({ agent, name, size = 18 }: { agent: Agent | null; name: string; size?: number }) {
  const who = usePeerIdentity(agent, name)
  if (who.professional) return <>{who.logo(size)}</>
  return agent
    ? <BlobCanvas decorative color={agentColorHex(agent.color)} size={size} mood="idle" look={agentLook(agent)} label={name} />
    : <span className="team-chip-dot" aria-hidden="true">{name.slice(0, 1)}</span>
}

/**
 * The notice that follows an approved hire: "Hired <faces> <names> into <project>".
 * With no `agentIds` (an older daemon, or a lane that has not landed) it renders
 * exactly the plain notice it replaced, so nothing breaks.
 */
export function HireNoticeChip({ text, meta, agents }: { text: string; meta: unknown; agents: readonly Agent[] }) {
  const raw = meta && typeof meta === 'object' ? meta as HireMeta : {}
  const ids = stringList(raw.agentIds)
  if (!ids.length) return <div className="team-chip-row"><span className="team-notice">{text}</span></div>
  const names = stringList(raw.names)
  const projectName = typeof raw.projectName === 'string' && raw.projectName.trim() ? raw.projectName.trim() : null
  // A hired employee may be hidden, so the lookup uses the whole roster.
  const hired = ids.map((id, index) => {
    const agent = agents.find((item) => item.id === id) ?? null
    return { id, agent, name: agent?.name ?? names[index] ?? (ids.length === 1 ? text : 'Teammate') }
  })
  const label = hired.map((item) => item.name).join(', ')
  const accent = hired[0]?.agent ? { ['--chip-accent' as string]: agentColorHex(hired[0].agent.color) } : undefined
  return <div className="team-chip-row">
    <span className="team-chip hire" style={accent} aria-label={`Hired ${label}${projectName ? ` into ${projectName}` : ''}`}>
      <span>Hired</span>
      <span className="team-chip-faces" aria-hidden="true">{hired.map((item) => <MiniFace key={item.id} agent={item.agent} name={item.name} />)}</span>
      <b>{label}</b>
      {projectName && <em className="team-chip-topic">into {projectName}</em>}
    </span>
  </div>
}
