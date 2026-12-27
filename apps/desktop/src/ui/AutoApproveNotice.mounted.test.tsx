// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { Agent } from '../types'
import { AutoApproveNotice, markAutoApproveTold } from './AutoApproveNotice'

const agent = (name: string, mode: string, extra: Partial<Agent> = {}) => ({ id: name, name, color: '#82aaff', runtimeId: 'r', sortOrder: 0, effectiveApprovalMode: mode, ...extra }) as Agent
let host: HTMLDivElement
let root: Root
const show = (agents: Agent[], known = true, onReview = () => {}) => act(() => root.render(<AutoApproveNotice agents={agents} known={known} onReview={onReview} />))
const press = (label: string) => act(() => [...host.querySelectorAll('button')].find((button) => button.textContent === label)!.click())
beforeEach(() => { localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove() })

it('names who it is about, once', () => {
  const team = [agent('Ada', 'auto'), agent('Ben', 'ask'), agent('Cleo', 'auto'), agent('Dan', 'auto'), agent('Old', 'auto', { archived: true })]
  show(team)
  expect(host.textContent).toContain('Ada, Cleo and 1 more run everything without asking')
  expect(host.textContent).not.toContain('Ben')
  press('Got it')
  expect(host.textContent).toBe('')
  act(() => root.unmount())
  root = createRoot(host)
  show(team)
  expect(host.textContent).toBe('')
})

it('leads to the settings, and says nothing where nothing changed', () => {
  const review = vi.fn()
  show([agent('Ada', 'auto')], true, review)
  expect(host.textContent).toContain('Ada runs everything')
  press('Review')
  expect(review).toHaveBeenCalledOnce()
  localStorage.clear()
  for (const [team, known] of [[[agent('Ben', 'ask')], true], [[agent('Ada', 'auto')], false]] as const) {
    act(() => root.unmount())
    root = createRoot(host)
    show([...team], known)
    expect(host.textContent).toBe('')
  }
  markAutoApproveTold()
  act(() => root.unmount())
  root = createRoot(host)
  show([agent('Ada', 'auto')])
  expect(host.textContent).toBe('')
})
