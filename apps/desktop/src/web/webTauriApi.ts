// Retinue Web's stand-in for the Tauri event and window modules: events between the shell's windows do
// not exist in a tab, and the window calls (drag, minimise, file drop) have nothing to act on.
const eventListeners = new Map<string, Set<(event: { payload: unknown }) => void>>()
export async function listen<T>(name: string, handler: (event: { payload: T }) => void) {
  const listeners = eventListeners.get(name) ?? new Set()
  listeners.add(handler as (event: { payload: unknown }) => void)
  eventListeners.set(name, listeners)
  return () => listeners.delete(handler as (event: { payload: unknown }) => void)
}
export async function emit(name: string, payload?: unknown) {
  for (const handler of eventListeners.get(name) ?? []) handler({ payload })
}
export enum UserAttentionType { Critical = 1, Informational = 2 }
export function getCurrentWindow() {
  return {
    onDragDropEvent: async () => () => undefined, requestUserAttention: async () => undefined,
    startDragging: async () => undefined, minimize: async () => undefined, toggleMaximize: async () => undefined,
    close: async () => undefined, isMaximized: async () => false, onResized: async () => () => undefined,
  }
}
export function getCurrentWebviewWindow() {
  return { listen }
}
/** The Tauri core module in a tab: no shell, so `isTauri` is false and a native command rejects. */
export function isTauri() { return false }
export async function invoke<T>(command: string, args?: unknown): Promise<T> {
  void args
  throw new Error(`Not available in Retinue Web: ${command}. Use the Retinue desktop app for this.`)
}
