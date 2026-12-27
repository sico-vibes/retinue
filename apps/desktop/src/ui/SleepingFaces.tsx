// The owner's own employees, asleep: what an empty Team or Tasks page shows in place of an icon. Nobody is invented for
// it, and the page passes only those who are free, so a face never sleeps beside a line that says it is working.
import type { Agent } from '../types'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { agentColorHex } from './agentColor'

const MOST = 5

export function SleepingFaces({ agents }: { agents: readonly Agent[] }) {
  return <>{agents.slice(0, MOST).map((agent) => <BlobCanvas key={agent.id} decorative mini color={agentColorHex(agent.color)} size={32} mood="sleeping" look={agentLook(agent)} label={agent.name} />)}</>
}
