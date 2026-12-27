// Small text and value helpers shared by the main window (App.tsx) and the companion (Companion.tsx).

export function recordFrom(value: unknown): Record<string, unknown> { return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {} }

export function formatBytes(bytes: number) { return bytes < 1024 ? `${bytes} B` : bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KB` : bytes < 1024 ** 3 ? `${(bytes / (1024 * 1024)).toFixed(1)} MB` : `${(bytes / 1024 ** 3).toFixed(1)} GB` }

export function formatCount(value: number) { return new Intl.NumberFormat(undefined, { notation: value >= 10_000 ? 'compact' : 'standard', maximumFractionDigits: 1 }).format(value) }

/** A daemon failure as a sentence, with the model and effort refusals rewritten for people. */
export function messageOf(reason: unknown) {
  const message = reason instanceof Error ? reason.message : typeof reason === 'string' ? reason : 'The local daemon request failed.'
  if (/selected model does not support this effort|thinking is not supported by the selected model/i.test(message)) {
    return 'This effort is not available for the selected model. Choose a listed effort or reset to that model’s default; the model choice is unchanged.'
  }
  if (/choose a concrete model|model selections cannot be unset/i.test(message)) {
    return 'Choose a concrete model in the conversation controls before sending. No provider default was selected.'
  }
  return message
}
