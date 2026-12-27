// Kept as the short name Settings uses; the control itself is the shared one in parts (22 December 2026).
import { Segments } from './parts'

export type SegmentOption<T extends string> = { value: T; label: string }
export function SegmentedControl<T extends string>({ value, options, label, onChange }: {
  value: T
  options: readonly SegmentOption<T>[]
  label: string
  onChange: (value: T) => void
}) {
  return <Segments label={label} value={value} options={options} onChange={onChange} />
}
