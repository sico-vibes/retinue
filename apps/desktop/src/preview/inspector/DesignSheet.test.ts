import { describe, expect, it } from 'vitest'
import main from '../../main.tsx?raw'
import sheet from './DesignSheet.tsx?raw'

// B-37: the design sheet showed parts under stylesheets the app does not ship, so what it showed was not what people saw.
const styles = (source: string) => [...source.matchAll(/^import '(?:\.\/|\.\.\/\.\.\/)(ui\/[^']+\.css)'/gm)].map((match) => match[1])

describe('the design sheet', () => {
  it('loads the stylesheets the app loads, in the same order', () => {
    expect(styles(main).length).toBeGreaterThan(10)
    expect(styles(sheet)).toEqual(styles(main))
  })
})
