// The word the UI uses for a character: an employee (owner, 9 November 2026), who wears a profile picture and is
// hired into projects. In Professional mode the same object is an agent (owner, 28 November 2026). Kept as a helper
// so copy has one place to change.

import { useThemeStyle } from '../blob/retinue'
import type { ThemeStyle } from './appearance'
import { currentWorkMode, useWorkMode, type WorkMode } from './workMode'

export interface EntityNounOptions {
  plural?: boolean
  capital?: boolean
}

export function entityNoun(_style: ThemeStyle, options: EntityNounOptions = {}, mode: WorkMode = currentWorkMode()): string {
  const word = (mode === 'professional' ? 'agent' : 'employee') + (options.plural ? 's' : '')
  return options.capital ? word[0]!.toUpperCase() + word.slice(1) : word
}

export function useEntityNoun(options: EntityNounOptions = {}): string {
  return entityNoun(useThemeStyle(), options, useWorkMode())
}

/** What the CEO is called: in Professional mode it is the orchestrator (owner, 28 November 2026). */
export function managerTitle(mode: WorkMode, capital = true): string {
  const word = mode === 'professional' ? 'orchestrator' : 'CEO'
  return capital && word !== 'CEO' ? word[0]!.toUpperCase() + word.slice(1) : word
}
export function useManagerTitle(capital = true): string {
  return managerTitle(useWorkMode(), capital)
}
