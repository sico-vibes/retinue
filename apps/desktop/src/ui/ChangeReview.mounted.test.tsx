// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import { ChangeReview, REVIEW_ROWS, reviewFiles } from './ChangeReview'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const edit = (id: string, path: string, diff: string, extra: Record<string, unknown> = {}) => ({ id, path, createdAt: `2026-11-29T10:00:0${id.slice(-1)}Z`, detail: { diff, ...extra } })

it('groups a turn by file, sums the counts and names the file before its folder', () => {
  const folder = 'C:/work/site-retinue/own-copy'
  const inside = String.raw`c:\work\site-retinue\own-copy\crates\daemon\src\catalog.rs`
  const outside = String.raw`C:\work\site-retinue\own-copy-other\outside.ts`
  const files = [
    edit('e1', inside, '@@ -1 +1,2 @@\n-old\n+new\n+test'),
    edit('e2', outside, '@@ -1 +1 @@\n-a\n+b', { change: 'add' }),
    edit('e3', inside, '@@ -4,2 +4 @@\n-x\n-y\n+z', { diffClipped: true }),
  ]
  const onDiff = vi.fn(), onRevert = vi.fn(), onKeep = vi.fn(), onReview = vi.fn()
  const host = document.createElement('div')
  const root = createRoot(host)
  try {
    act(() => root.render(<ChangeReview folder={folder} files={files} dismissed={[]} onKeep={onKeep} onRevert={onRevert} onDiff={onDiff} onReview={onReview} />))
    const rows = [...host.querySelectorAll('li')]
    expect(rows).toHaveLength(2)
    expect(host.querySelector('.change-review-head')?.textContent).toContain('Changed 2 files')
    expect(host.querySelector('.change-review-head .review-counts')?.getAttribute('aria-label')).toBe('4 added, 4 removed')
    const catalog = rows.find((row) => row.querySelector('.review-name')?.textContent === 'catalog.rs')!
    expect(catalog.querySelector('.review-folder')?.textContent).toBe('crates/daemon/src')
    expect(catalog.querySelector('.review-counts')?.getAttribute('aria-label')).toBe('3 added, 3 removed')
    expect(catalog.querySelector('.review-path')?.getAttribute('aria-label')).toBe(`Modified ${inside}, 2 edits`)
    expect(rows.find((row) => row !== catalog)?.getAttribute('data-change')).toBe('A')
    // A clipped diff can't be undone here, for the file or the turn.
    expect(catalog.querySelector<HTMLButtonElement>('[aria-label^="Undo"]')?.disabled).toBe(true)
    expect([...host.querySelectorAll<HTMLButtonElement>('.change-review-head button')].find((b) => b.textContent === 'Undo all')?.disabled).toBe(true)
    act(() => catalog.querySelector<HTMLButtonElement>('.review-path')!.click())
    expect(onDiff).toHaveBeenCalledWith(inside, `${files[0].detail.diff}\n${files[2].detail.diff}`)
    act(() => [...host.querySelectorAll<HTMLButtonElement>('.change-review-head button')].find((b) => b.textContent === 'Keep all')!.click())
    expect(onKeep).toHaveBeenCalledWith(expect.arrayContaining(['e1', 'e2', 'e3']))
    act(() => [...host.querySelectorAll<HTMLButtonElement>('.change-review-head button')].find((b) => b.textContent?.startsWith('Review'))!.click())
    expect(onReview).toHaveBeenCalledOnce()
  } finally {
    act(() => root.unmount())
  }
})

it('undoes newest first and folds long lists behind Show all', () => {
  const files = Array.from({ length: REVIEW_ROWS + 3 }, (_, index) => edit(`e${index}`, `src/f${String(index).padStart(2, '0')}.ts`, '@@ -1 +1 @@\n-a\n+b'))
  files.push(edit('e9', 'src/f00.ts', '@@ -1 +1 @@\n-b\n+c'))
  const onRevert = vi.fn()
  const host = document.createElement('div')
  const root = createRoot(host)
  try {
    act(() => root.render(<ChangeReview files={files} dismissed={['e1']} onKeep={vi.fn()} onRevert={onRevert} onDiff={vi.fn()} />))
    expect(host.querySelectorAll('li')).toHaveLength(REVIEW_ROWS)
    const more = host.querySelector<HTMLButtonElement>('.change-review-more')!
    expect(more.textContent).toBe(`Show all ${REVIEW_ROWS + 2}`)
    act(() => more.click())
    expect(host.querySelectorAll('li')).toHaveLength(REVIEW_ROWS + 2)
    act(() => host.querySelector<HTMLButtonElement>('[aria-label="Undo src/f00.ts"]')!.click())
    expect(onRevert.mock.calls[0][0].map((item: { id: string }) => item.id)).toEqual(['e9', 'e0'])
    expect(reviewFiles(files, ['e1']).some((row) => row.path === 'src/f01.ts')).toBe(false)
  } finally {
    act(() => root.unmount())
  }
})
