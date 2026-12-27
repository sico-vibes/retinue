import { describe, expect, it } from 'vitest'
import { COLOUR_LIMIT, colourCode, colourLines, isDiffLanguage, languageForPath, languageOf, type CodeLanguage } from './codeColour'

const kinds = (code: string, language: CodeLanguage) => colourCode(code, language).filter((token) => token.kind).map((token) => `${token.kind}:${token.text.trim()}`)

describe('code colours', () => {
  it('knows the usual names for a language, from a fence or a file', () => {
    expect([languageOf('TypeScript'), languageOf('tsx title=a.tsx'), languageOf('bash'), languageOf('yml'), languageOf('text'), languageOf('')]).toEqual(['js', 'js', 'shell', 'config', null, null])
    expect([languageForPath('src/ui/App.tsx'), languageForPath('crates\\a\\main.rs'), languageForPath('Dockerfile'), languageForPath('notes')]).toEqual(['js', 'rust', 'shell', null])
    expect([isDiffLanguage('diff'), isDiffLanguage('patch'), isDiffLanguage('different')]).toEqual([true, true, false])
  })

  it('never loses or changes a character', () => {
    const samples: Array<[CodeLanguage, string]> = [
      ['js', "const a = `x ${b} y` // it's\nif (/['\"]/.test(a)) return 1_000.5e3 /* open"],
      ['rust', "fn a<'a>(x: &'a str) -> char { 'x' } // \"'"], ['python', 'def f(x):\n  """doc\n  """\n  return f"{x}" # done'],
      ['shell', "$ npm test && echo 'a#b' # note"], ['markup', "<a href=\"x\">don't</a><!-- c"], ['config', '[tool.x]\nname = "a" # c\nlist:\n  - key: 1'],
      ['json', '{"a": [1, -2.5, true, null, "b"]}'], ['css', '.a:hover { color: #fff; width: 1.5rem !important }'], ['sql', "select * from t where a = 'x' -- c"], ['c', '#include <a.h>\nint main() { return 0; }'],
    ]
    for (const [language, code] of samples) expect(colourCode(code, language).map((token) => token.text).join('')).toBe(code)
  })

  it('tells comments, text, keywords, numbers and names apart', () => {
    expect(kinds("const total = sum(1, 'two') // three", 'js')).toEqual(['keyword:const', 'name:sum', 'number:1', "string:'two'", 'comment:// three'])
    // A lifetime is not the start of a string.
    expect(kinds("fn first<'a>(x: &'a str)", 'rust')).toEqual(['keyword:fn', 'keyword:str'])
    expect(kinds('SELECT id FROM runs', 'sql')).toEqual(['keyword:SELECT', 'keyword:FROM'])
    expect(kinds('{"a": "b"}', 'json')).toEqual(['name:"a"', 'string:"b"'])
    expect(kinds('npm run build # note', 'shell')).toEqual(['name:npm', 'comment:# note'])
    expect(kinds("<p>don't</p>", 'markup').some((kind) => kind.startsWith('string'))).toBe(false)
  })

  it('leaves unknown languages and very long code plain', () => {
    expect(colourCode('const a = 1', null)).toEqual([{ kind: null, text: 'const a = 1' }])
    const long = 'const a = 1\n'.repeat(COLOUR_LIMIT / 10)
    expect(colourCode(long, 'js')).toEqual([{ kind: null, text: long }])
  })
})

describe('colourLines', () => {
  it('keeps every line whole, and a comment over several lines in one colour', () => {
    const lines = ['/* one', 'two */', '', 'const a = 1']
    const out = colourLines(lines, 'js')
    expect(out.map((tokens) => tokens.map((token) => token.text).join(''))).toEqual(lines)
    expect(out[1]![0]!.kind).toBe('comment')
    expect(out[3]![0]!.kind).toBe('keyword')
  })
})
