// 3 December 2026: which coding-agent CLIs have a newer release, and the one
// button that installs every waiting update. The daemon decides all of it
// (`runtime.updates.*` in `crates/retinue-daemon/src/agent_install.rs`); this
// file only names the answers and reads them defensively, so the window never
// invents an update or a version.
import { rpc } from './tauri'

/** Why a listed update cannot be installed right now. `null` means it can. */
export type AgentUpdateBlock = 'running_turn' | 'needs_consent' | 'no_source' | 'unsupported'

export interface AgentUpdate {
  provider: string
  displayName: string
  installedVersion: string
  latestVersion: string
  /** `adopt` is the owner's own install, `manage` a copy Retinue keeps. */
  mode: 'adopt' | 'manage'
  /** Retinue has a way to install this update at all. A `blocked` row still can. */
  canUpdate: boolean
  blocked: AgentUpdateBlock | null
  /** The host a consent card names, present only when consent is what is missing. */
  consentHost?: string
}

export interface AgentUpdates {
  /** When the daemon last asked the publishers; `null` before the first check. */
  checkedAt: string | null
  updates: AgentUpdate[]
}

export interface AgentUpdateSkip {
  provider: string
  reason: AgentUpdateBlock
}

/** One install-all: either the run it started, or that it joined the one running. */
export type AgentInstallAll = { started: string[]; skipped: AgentUpdateSkip[] } | { joined: true }

const BLOCKS: readonly AgentUpdateBlock[] = ['running_turn', 'needs_consent', 'no_source', 'unsupported']
const text = (value: unknown) => typeof value === 'string' && value.trim() ? value : null
const record = (value: unknown) => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : null

/** One row, or `null` when it is not one this window can show. */
function parseAgentUpdate(value: unknown): AgentUpdate | null {
  const row = record(value)
  const provider = text(row?.provider)
  const installedVersion = text(row?.installedVersion)
  const latestVersion = text(row?.latestVersion)
  const mode = row?.mode === 'adopt' || row?.mode === 'manage' ? row.mode : null
  if (!row || !provider || !installedVersion || !latestVersion || !mode) return null
  const blocked = BLOCKS.find((known) => known === row.blocked) ?? null
  const consentHost = text(row.consentHost)
  return {
    provider,
    displayName: text(row.displayName) ?? provider,
    installedVersion,
    latestVersion,
    mode,
    canUpdate: row.canUpdate === true,
    blocked,
    ...(consentHost ? { consentHost } : {}),
  }
}

/** Whatever the daemon sent, as complete rows. A row it cannot read is left out. */
export function parseAgentUpdates(value: unknown): AgentUpdates {
  const answer = record(value)
  const rows = Array.isArray(answer?.updates) ? answer.updates : []
  return {
    checkedAt: text(answer?.checkedAt),
    updates: rows.flatMap((row): AgentUpdate[] => {
      const parsed = parseAgentUpdate(row)
      return parsed ? [parsed] : []
    }),
  }
}

export function parseAgentInstallAll(value: unknown): AgentInstallAll {
  const answer = record(value)
  if (answer?.joined === true) return { joined: true }
  const started = Array.isArray(answer?.started) ? answer.started.filter((name): name is string => typeof name === 'string') : []
  const skipped = Array.isArray(answer?.skipped)
    ? answer.skipped.flatMap((row): AgentUpdateSkip[] => {
      const item = record(row)
      const provider = text(item?.provider)
      const reason = BLOCKS.find((known) => known === item?.reason)
      return provider && reason ? [{ provider, reason }] : []
    })
    : []
  return { started, skipped }
}

/** Whether the one button would install this row now. */
export const installable = (update: Pick<AgentUpdate, 'canUpdate' | 'blocked'>) => update.canUpdate && update.blocked === null

/** The cached list. It never reaches a publisher; before a check it is empty. */
export async function listAgentUpdates(): Promise<AgentUpdates> {
  return parseAgentUpdates(await rpc<unknown>('runtime.updates.list'))
}

/** Asks every installed provider's publisher now. Reads only; installs nothing. */
export async function checkAgentUpdates(): Promise<AgentUpdates> {
  return parseAgentUpdates(await rpc<unknown>('runtime.updates.check'))
}

/** Installs every listed update that can be installed, one after another. */
export async function installAllAgentUpdates(): Promise<AgentInstallAll> {
  return parseAgentInstallAll(await rpc<unknown>('runtime.updates.installAll', { confirm: true }))
}
