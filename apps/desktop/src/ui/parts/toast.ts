// Short notices in the corner. One list for the window; <Toasts /> draws it once, in App.
import { useSyncExternalStore } from 'react'

export type ToastTone = 'neutral' | 'success' | 'danger'
export interface Toast { id: number; text: string; tone: ToastTone; action?: { label: string; run: () => void } }
const LIFE_MS = 5000, ACTION_LIFE_MS = 8000, MAX = 3
let list: readonly Toast[] = []
let next = 1
const timers = new Map<number, ReturnType<typeof setTimeout>>()
const listeners = new Set<() => void>()
const publish = (value: readonly Toast[]) => { list = value; for (const listener of listeners) listener() }

export function dismissToast(id: number) {
  clearTimeout(timers.get(id)); timers.delete(id)
  if (list.some((item) => item.id === id)) publish(list.filter((item) => item.id !== id))
}
/** A failure stays until it is dismissed; anything else leaves after five seconds, or eight when it offers something to press. The same words never stack. */
export function toast(text: string, options: { tone?: ToastTone; action?: Toast['action'] } = {}): number {
  const tone = options.tone ?? 'neutral', id = next++
  for (const item of list) if (item.text === text) dismissToast(item.id)
  // Room is made by the oldest routine notice first. A failure gives way only to a newer failure.
  const routine = list.filter((item) => item.tone !== 'danger'), failures = list.filter((item) => item.tone === 'danger')
  for (const item of [...routine, ...(tone === 'danger' ? failures : [])].slice(0, Math.max(0, list.length - MAX + 1))) dismissToast(item.id)
  publish([...list, { id, text, tone, ...(options.action ? { action: options.action } : {}) }])
  if (tone !== 'danger') timers.set(id, setTimeout(() => dismissToast(id), options.action ? ACTION_LIFE_MS : LIFE_MS))
  return id
}
export function useToasts(): readonly Toast[] {
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => { listeners.delete(listener) } }, () => list, () => list)
}
