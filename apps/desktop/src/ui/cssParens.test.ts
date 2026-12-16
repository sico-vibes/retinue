import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const root = fileURLToPath(new URL('..', import.meta.url))

function cssFiles(folder: string): string[] {
  return readdirSync(folder).flatMap((name) => {
    const path = join(folder, name)
    if (statSync(path).isDirectory()) return cssFiles(path)
    return name.endsWith('.css') ? [path] : []
  })
}

/** Declarations whose brackets do not pair up. The browser drops such a declaration without a word, which is how the
 *  Local and Remote switch lost its corners: `border-radius: var(--corner))`. */
function unbalanced(css: string): string[] {
  return css
    .replace(/\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/g, '')
    .split(/[;{}]/)
    .filter((part) => part.split('(').length !== part.split(')').length)
    .map((part) => part.trim())
}

describe('stylesheets', () => {
  it('has no declaration with unpaired brackets', () => {
    const broken = cssFiles(root).flatMap((path) => unbalanced(readFileSync(path, 'utf8')).map((part) => `${relative(root, path)}: ${part}`))
    expect(broken).toEqual([])
  })
})
