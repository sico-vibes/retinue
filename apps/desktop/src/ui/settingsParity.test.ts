import { describe, expect, it } from 'vitest'
import catalogue from '../../../../crates/retinue-daemon/src/setting_catalog.rs?raw'
import { SETTINGS_INDEX, canonicalSettingsPage, type SettingsPageName } from './settingsIndex'

// B-28: one list of settings. The window's is settingsIndex.ts; the daemon's is setting_catalog.rs, which is what an
// agent reads through list_settings. A setting in one and not in the other must be named here, with the reason.
const daemon = new Map([...catalogue.matchAll(/Spec \{ key: "([^"]+)", page: "([^"]+)"/g)].map((match) => [match[1]!, match[2]!]))
const index = new Map(SETTINGS_INDEX.filter((entry) => !entry.via).map((entry) => [entry.key, entry]))

/** On a page, not in the daemon's list. */
const NOT_IN_CATALOGUE: Record<string, string> = {
  closeToTray: 'the shell keeps its own copy; not listed for agents yet',
  'settled.autoDelete.enabled': 'kept from agents: it deletes conversations for good with no card to approve',
  'settled.autoDelete.afterHours': 'kept from agents: it deletes conversations for good with no card to approve',
  'storage.toolOutputDays': 'kept from agents: it clears stored output for good with no card to approve',
  'mcp.allowDeletionWithoutAsking': 'guarded: an agent may not change what agents may do',
  'experimental.ownerComputer': "guarded: the owner's own computer",
  'permissions.default_mode': 'guarded: the default approval mode',
}
/** In the daemon's list, on no page. */
const NOT_ON_A_PAGE: Record<string, string> = {
  'appearance.glass': 'belonged to a look that is gone', 'appearance.wallpaper': 'belonged to a look that is gone',
  'appearance.themes': 'the installed themes; the Themes row writes it',
  'experimental.retinue': 'the way the window was first set up', 'hints.seen': 'which hints were read', 'onboarding.tour': 'where the tour is',
  'experimental.usageTipDismissals': 'which notices were closed',
  'notifications.mutedProjects': 'set from the project itself', 'projects.folder': 'set when a project is added',
  'companion.pinnedBlobs': 'set by dragging', 'companion.positions': 'set by dragging',
  'speech.cloud.consent': 'written by the question that turns cloud speech on', 'speech.cloud.consentAt': 'written by the question that turns cloud speech on',
  ...Object.fromEntries(['claude', 'codex', 'opencode', 'grok', 'antigravity'].flatMap((agent) => [[`agents.${agent}.mode`, 'chosen in the install dialog'], [`agents.${agent}.autoUpdate`, 'chosen in the install dialog']])),
  'automations.maxConcurrent': 'set on the Schedules page or by an agent', 'automations.paused': 'set on the Schedules page or by an agent',
  'task.concurrency.max': 'set on the Tasks page or by an agent', 'task.globalPaused': 'set on the Tasks page or by an agent',
  'agents.todoInstruction': 'agents only: no row yet', 'diagnostics.logLevel': 'agents only: no row yet', 'questions.expirySecs': 'agents only: no row yet', 'turns.continueEmpty': 'agents only: no row yet',
}
/** The same setting, filed under another page. */
const OTHER_PAGE: Record<string, string> = { 'profile.about': 'the window shows what employees are told about you with their memory' }

describe('the settings list and the daemon\'s', () => {
  it('reads the daemon list', () => { expect(daemon.size).toBeGreaterThan(80) })

  it('names every setting on a page to the daemon, or says why not', () => {
    expect([...index.keys()].filter((key) => !daemon.has(key)).sort()).toEqual(Object.keys(NOT_IN_CATALOGUE).sort())
  })

  it('shows every setting the daemon lists, or says why not', () => {
    expect([...daemon.keys()].filter((key) => !index.has(key as never)).sort()).toEqual(Object.keys(NOT_ON_A_PAGE).sort())
  })

  it('files each one under the same page', () => {
    const elsewhere = [...index.values()].filter((entry) => daemon.has(entry.key) && canonicalSettingsPage(daemon.get(entry.key) as SettingsPageName) !== canonicalSettingsPage(entry.page))
    expect(elsewhere.map((entry) => entry.key)).toEqual(Object.keys(OTHER_PAGE))
  })

  it('gives each row one key, a name and words to find it by', () => {
    expect(new Set(SETTINGS_INDEX.map((entry) => entry.key)).size).toBe(SETTINGS_INDEX.length)
    for (const entry of SETTINGS_INDEX) { expect(entry.label, entry.key).toBeTruthy(); expect(entry.keywords, entry.key).toBeTruthy() }
    const keys = new Set<string>(SETTINGS_INDEX.map((entry) => entry.key))
    for (const entry of SETTINGS_INDEX) if (entry.within) expect(keys.has(entry.within), entry.key).toBe(true)
  })
})
