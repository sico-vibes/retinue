// This window's own small choices in the Desk layout: folded or not, and whose conversations the list shows.
import { useSyncExternalStore } from 'react'

const FOLD_KEY = 'retinue.desk.folded'
const listeners = new Set<() => void>()
const subscribe = (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener) } }
const publish = () => { for (const listener of listeners) listener() }
let folded = (() => { try { return localStorage.getItem(FOLD_KEY) === '1' } catch { return false } })()
let filter: string | null = null

export function setDeskFolded(value: boolean) { folded = value; try { localStorage.setItem(FOLD_KEY, value ? '1' : '0') } catch { /* until the window closes */ } publish() }
export function toggleDeskFold() { setDeskFolded(!folded) }
export function useDeskFold(): [boolean, (value: boolean) => void] { return [useSyncExternalStore(subscribe, () => folded, () => false), setDeskFolded] }
export function deskFilter() { return filter }
export function setDeskFilter(agentId: string | null) { if (filter !== agentId) { filter = agentId; publish() } }
export function useDeskFilter(): string | null { return useSyncExternalStore(subscribe, () => filter, () => null) }
