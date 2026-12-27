import { Fragment, useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react'
import { Check, ChevronDown, Search } from 'lucide-react'
import { cssFontFamily, FONT_CATALOGUE } from './fonts'
import { fontList, searchFonts, type FontListEntry } from './fontList'
import { loadSystemFonts, type SystemFontResult } from './systemFonts'
import { SettingsRow } from './SettingsParts'
import type { SettingKey } from './settingsIndex'
import './appearancePage.css'

const PAGE = 80

type Option = { key: string; entry?: FontListEntry; isDefault?: boolean }
type SystemState = { status: 'idle' | 'loading' | 'ready' | 'unavailable'; families: string[] }

export type FontPickerProps = {
  kind: 'ui' | 'mono' | 'heading'
  settingKey?: SettingKey
  label: string
  hint?: ReactNode
  value: string
  open: boolean
  onOpenChange: (open: boolean) => void
  onPick: (value: string) => void
  /** Shown beside the default row and under the row title: what the empty value resolves to. */
  defaultDetail: string
  /** Tests pass a loader; the app reads the installed fonts through Local Font Access. */
  load?: () => Promise<SystemFontResult>
}

/**
 * The searchable font list behind every font row in Settings > Appearance
 * (owner, 10 December 2026). Each name is drawn in its own face, the current
 * choice carries a check, and installed system fonts follow Retinue's own.
 * Arrow keys, Enter, Escape and typing all work from the search field; closing
 * returns focus to the row's trigger.
 */
export function FontPicker({ kind, settingKey, label, hint, value, open, onOpenChange, onPick, defaultDetail, load = loadSystemFonts }: FontPickerProps) {
  const [query, setQuery] = useState('')
  const [active, setActive] = useState(0)
  const [limit, setLimit] = useState(PAGE)
  const [system, setSystem] = useState<SystemState>({ status: 'idle', families: [] })
  const started = useRef(false)
  const trigger = useRef<HTMLButtonElement>(null)
  const panel = useRef<HTMLDivElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const sentinel = useRef<HTMLDivElement>(null)
  const listId = `font-list-${useId().replaceAll(':', '')}`
  const optionId = (index: number) => `${listId}-option-${index}`

  useEffect(() => {
    if (!open) { setQuery(''); setActive(0); setLimit(PAGE); return }
    for (const font of FONT_CATALOGUE) void font.load()
    search.current?.focus({ focusVisible: false } as FocusOptions)
  }, [open])

  useEffect(() => {
    if (!open || started.current) return
    started.current = true
    setSystem({ status: 'loading', families: [] })
    void load().then(setSystem).catch(() => setSystem({ status: 'unavailable', families: [] }))
  }, [open, load])

  const lists = useMemo(() => fontList(system.families, kind === 'mono' ? ['Mono', 'Pixel'] : undefined), [kind, system.families])
  const bundled = useMemo(() => searchFonts(lists.bundled, query), [lists.bundled, query])
  const installed = useMemo(() => searchFonts(lists.system, query), [lists.system, query])
  const shownInstalled = installed.slice(0, limit)
  const more = installed.length > shownInstalled.length
  const options = useMemo<Option[]>(() => [
    { key: 'default', isDefault: true },
    ...bundled.map((entry) => ({ key: `bundled:${entry.value}`, entry })),
    ...shownInstalled.map((entry) => ({ key: `system:${entry.value}`, entry })),
  ], [bundled, shownInstalled])

  useEffect(() => { setActive((current) => Math.min(current, Math.max(options.length - 1, 0))) }, [options.length])
  useEffect(() => {
    if (!open) return
    list.current?.querySelector<HTMLElement>(`[data-font-index="${active}"]`)?.scrollIntoView?.({ block: 'nearest' })
  }, [active, open, query])
  useEffect(() => {
    if (!open || !more || typeof IntersectionObserver === 'undefined') return
    const node = sentinel.current
    if (!node) return
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) setLimit((current) => current + PAGE)
    }, { root: list.current, rootMargin: '160px' })
    observer.observe(node)
    return () => observer.disconnect()
  }, [open, more, limit, query])
  useEffect(() => {
    if (!open) return
    const outside = (event: PointerEvent) => {
      const target = event.target as Node
      if (panel.current?.contains(target) || trigger.current?.contains(target)) return
      onOpenChange(false)
    }
    document.addEventListener('pointerdown', outside)
    return () => document.removeEventListener('pointerdown', outside)
  }, [open, onOpenChange])

  const close = (refocus: boolean) => {
    onOpenChange(false)
    if (refocus) trigger.current?.focus({ focusVisible: false } as FocusOptions)
  }
  const choose = (option: Option | undefined) => {
    if (!option) return
    close(true)
    onPick(option.entry?.value ?? '')
  }
  const step = (direction: 1 | -1) => {
    if (!options.length) return
    if (direction === 1 && more && active >= options.length - 1) {
      setLimit((current) => current + PAGE)
      setActive(options.length)
      return
    }
    setActive((active + direction + options.length) % options.length)
  }
  const onSearchKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); close(true); return }
    if (event.key === 'ArrowDown') { event.preventDefault(); step(1); return }
    if (event.key === 'ArrowUp') { event.preventDefault(); step(-1); return }
    if (event.key === 'Enter') { event.preventDefault(); choose(options[active]); }
  }

  const current = value ? FONT_CATALOGUE.find((font) => font.id === value)?.label ?? value : 'Default'
  const noun = label.replace(/ font$/i, '').toLocaleLowerCase()
  const empty = !bundled.length && !installed.length && Boolean(query.trim()) && system.status !== 'loading'
  return <>
    <SettingsRow settingKey={settingKey} label={label} hint={hint} detail={value ? undefined : defaultDetail}>
      <button ref={trigger} type="button" className="font-toggle" aria-expanded={open} aria-haspopup="listbox" aria-controls={open ? listId : undefined} aria-label={`${label}: ${current}`} onClick={() => open ? close(true) : onOpenChange(true)}>
        <span className="font-toggle-label">{current}</span><ChevronDown size={14} aria-hidden="true" />
      </button>
    </SettingsRow>
    {open && <div ref={panel} className="settings-row stacked font-panel" data-font-picker="" onBlur={(event) => { const next = event.relatedTarget as Node | null; if (!next) { onOpenChange(false); return } if (panel.current?.contains(next) || trigger.current?.contains(next)) return; onOpenChange(false) }}>
      <div className="font-choice">
        <label className="font-search-shell">
          <Search size={14} aria-hidden="true" />
          <input ref={search} className="text-input font-search" type="text" role="combobox" aria-expanded="true" aria-controls={listId} aria-autocomplete="list" aria-activedescendant={options.length ? optionId(active) : undefined} aria-label={`Search ${noun} fonts`} placeholder="Search fonts…" spellCheck={false} autoComplete="off" value={query} onChange={(event) => { setQuery(event.target.value); setActive(0); setLimit(PAGE) }} onKeyDown={onSearchKeyDown} />
        </label>
        {system.status === 'loading' && <p className="font-list-status" role="status">Looking for installed fonts…</p>}
        {system.status === 'unavailable' && <p className="font-list-status" role="status">Installed fonts are not available here. Showing Retinue's fonts.</p>}
        <div ref={list} id={listId} className="font-list" role="listbox" aria-label={`${noun} fonts`}>
          {options.map((option, index) => {
            const entry = option.entry
            const selected = option.isDefault ? !value : entry?.value === value
            return <Fragment key={option.key}>
              {index === 1 && bundled.length > 0 && <div className="font-group-label" role="presentation">Retinue</div>}
              {index === 1 + bundled.length && shownInstalled.length > 0 && <div className="font-group-label" role="presentation">Installed fonts</div>}
              <button id={optionId(index)} data-font-index={index} type="button" role="option" tabIndex={-1} aria-selected={selected} className={`font-row${index === active ? ' active' : ''}${selected ? ' selected' : ''}`} onMouseDown={(event) => event.preventDefault()} onMouseMove={() => setActive(index)} onClick={() => choose(option)}>
                <span className="font-row-check" aria-hidden="true">{selected && <Check size={14} />}</span>
                <span className="font-row-name" style={entry && !entry.symbol ? { fontFamily: `${cssFontFamily(entry.family)}, var(--font-ui)` } : undefined}>{option.isDefault ? 'Default' : entry?.label}</span>
                {entry?.symbol && <span className="font-row-sample" aria-hidden="true" style={{ fontFamily: cssFontFamily(entry.family) }}>ABC</span>}
                {option.isDefault && <span className="font-row-detail">{defaultDetail}</span>}
              </button>
            </Fragment>
          })}
          {more && <div ref={sentinel} aria-hidden="true" />}
        </div>
        {empty && <p className="font-list-status" role="status">No fonts match “{query.trim()}”.</p>}
        {more && <div className="font-more-row"><button type="button" className="ghost-button small" onMouseDown={(event) => event.preventDefault()} onClick={() => setLimit((current) => current + PAGE)}>Show more fonts</button></div>}
      </div>
    </div>}
  </>
}
