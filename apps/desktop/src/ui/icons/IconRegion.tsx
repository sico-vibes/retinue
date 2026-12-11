import { createContext, type ReactNode } from 'react'
import type { IconPack } from './iconPackIds'

export const IconRegionContext = createContext<'nav' | 'content'>('content')
export const IconPreviewContext = createContext<IconPack | null>(null)

export function IconRegion({ value, children }: { value: 'nav' | 'content'; children: ReactNode }) {
  return <IconRegionContext.Provider value={value}>{children}</IconRegionContext.Provider>
}
