// Code colours, offline and without a dependency (22 December 2026). A small scanner, not a grammar: it knows comments,
// text, numbers, keywords and names for the usual languages, and leaves everything else plain. A wrong guess costs a
// colour, never a character: the tokens always join back to the exact source.

export type CodeKind = 'comment' | 'string' | 'keyword' | 'number' | 'name'
export type CodeToken = { kind: CodeKind | null; text: string }
type Rule = [CodeKind | 'word', RegExp]
type Language = { rules: Rule[]; keywords: Set<string>; insensitive?: boolean }

/** Longer code is drawn plain, so a huge block never holds up the page. */
export const COLOUR_LIMIT = 60_000

const words = (list: string) => new Set(list.split(' '))
const NUMBER: Rule = ['number', /(?<![\w$])(?:0[xob][\da-f_]+|\d[\d_]*(?:\.\d+)?(?:e[+-]?\d+)?)[a-z%]*/iy]
const WORD: Rule = ['word', /[\p{L}_$][\p{L}\p{N}_$]*/uy]
const DOUBLE: Rule = ['string', /"(?:\\.|[^"\\\n])*"/y]
const SINGLE: Rule = ['string', /'(?:\\.|[^'\\\n])*'/y]
const SLASHES: Rule = ['comment', /\/\/[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y]
const HASH: Rule = ['comment', /(?<![^\s;])#[^\n]*/y]
const BACKTICK: Rule = ['string', /`(?:\\[\s\S]|[^`\\])*`/y]
const CONSTANTS = words('true false null undefined None True False nil NaN Infinity NULL nullptr')

const cLike = (keywords: string, ...extra: Rule[]): Language => ({ rules: [SLASHES, ...extra, DOUBLE, SINGLE, NUMBER, WORD], keywords: words(keywords) })
const hashed = (keywords: string, ...extra: Rule[]): Language => ({ rules: [HASH, ...extra, DOUBLE, SINGLE, NUMBER, WORD], keywords: words(keywords) })

const LANGUAGES = {
  js: cLike('abstract as async await break case catch class const continue debugger declare default delete do else enum export extends finally for from function get if implements import in infer instanceof interface is keyof let namespace new of private protected public readonly return satisfies set static super switch this throw try type typeof var void while with yield any boolean never number object string symbol unknown', BACKTICK),
  python: hashed('and as assert async await break case class continue def del elif else except finally for from global if import in is lambda match nonlocal not or pass raise return self try while with yield', ['string', /[rbfu]{0,2}(?:"""[\s\S]*?(?:"""|$)|'''[\s\S]*?(?:'''|$))/iy]),
  rust: { rules: [SLASHES, DOUBLE, ['string', /'(?:\\[^']+|[^'\\\n])'/y], NUMBER, WORD], keywords: words('as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait type unsafe use where while bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize') } as Language,
  go: cLike('break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var bool byte error float32 float64 int int32 int64 rune string uint uint32 uint64', BACKTICK),
  c: cLike('abstract auto base bool break byte case catch char class const constexpr continue data default defer delegate delete do double else enum explicit extends extension extern final finally float for foreach friend fun func goto guard if implements import in include inline instanceof int interface internal is let long namespace new noexcept object operator out override package private protected protocol public readonly record ref return sealed self short signed sizeof static string struct super switch synchronized template this throw throws try typedef typename union unsigned using val var virtual void volatile when where while yield', ['keyword', /(?<![^\n])[ \t]*#[ \t]*\w+/y]),
  php: cLike('abstract and array as break case catch class clone const continue declare default do echo else elseif extends final finally fn for foreach function global if implements include instanceof interface match namespace new or private protected public readonly require require_once return static switch throw trait try use var while yield', HASH),
  ruby: hashed('alias and begin break case class def defined do else elsif end ensure for if in module next not or redo require rescue retry return self super then undef unless until when while yield attr_accessor attr_reader'),
  shell: hashed('case do done elif else esac export fi for function if in local return set then until while', ['name', /(?<=(?:^|\n|[|;&(])[ \t]*(?:\$ |> |PS> )?)(?!(?:case|do|done|elif|else|esac|export|fi|for|function|if|in|local|return|set|then|until|while)\b)[A-Za-z_.~/][\w./~-]*(?![\w=./-])/y]),
  sql: { rules: [['comment', /--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)/y], SINGLE, DOUBLE, NUMBER, WORD], insensitive: true, keywords: words('add all alter and as asc begin between by case check column commit constraint create cross default delete desc distinct drop else end exists foreign from full group having if in index inner insert into is join key left like limit not null offset on or order outer primary references returning right rollback select set table then transaction union unique update using values view when where with bigint boolean date integer int text timestamp varchar') } as Language,
  css: { rules: [['comment', /\/\*[\s\S]*?(?:\*\/|$)/y], DOUBLE, SINGLE, ['keyword', /@[\w-]+|!important\b/y], ['number', /#[\da-f]{3,8}\b|(?<![\w-])-?(?:\d+(?:\.\d+)?|\.\d+)[a-z%]*/iy], ['name', /[\w-]+(?=\s*:\s)/y], ['word', /[\w-]+/y]], keywords: new Set() } as Language,
  markup: { rules: [['comment', /<!--[\s\S]*?(?:-->|$)/y], ['keyword', /<\/?[A-Za-z][\w:.-]*|\/?>|<![^>]*>/y], ['name', /[\w:@.-]+(?=\s*=\s*["'{])/y], ['string', /(?<==\s*)(?:"[^"]*"|'[^']*')/y], ['word', /[\w]+/y]], keywords: new Set() } as Language,
  json: { rules: [SLASHES, ['name', /"(?:\\.|[^"\\\n])*"(?=\s*:)/y], DOUBLE, ['number', /-?\d+(?:\.\d+)?(?:e[+-]?\d+)?/iy], WORD], keywords: new Set() } as Language,
  config: hashed('', ['keyword', /(?<![^\n])[ \t]*\[[^\]\n]+\]+[ \t]*(?=\n|$|#)/y], ['name', /(?<=(?:^|\n)[ \t]*(?:- )?)[\w.@/-]+(?=[ \t]*(?:=|:(?:\s|$)))/y]),
} satisfies Record<string, Language>
export type CodeLanguage = keyof typeof LANGUAGES

const NAMES: Record<string, CodeLanguage> = {}
const alias = (language: CodeLanguage, names: string) => { for (const name of names.split(' ')) NAMES[name] = language }
alias('js', 'js jsx ts tsx mjs cjs mts cts javascript typescript typescriptreact javascriptreact vue svelte')
alias('python', 'py python python3 pyi')
alias('rust', 'rs rust')
alias('go', 'go golang')
alias('c', 'c h cc cpp cxx hpp c++ cs csharp c# java kt kts kotlin swift scala dart objc m mm')
alias('php', 'php')
alias('ruby', 'rb ruby')
alias('shell', 'sh bash zsh fish shell console shellsession terminal powershell ps1 pwsh bat cmd dockerfile makefile')
alias('sql', 'sql postgres postgresql mysql sqlite')
alias('css', 'css scss less sass')
alias('markup', 'html htm xml svg xhtml')
alias('json', 'json jsonc json5')
alias('config', 'yaml yml toml ini conf env properties')

/** The language a fence names ("ts", "TypeScript", "tsx title=a.tsx"), or null for one we do not colour. */
export function languageOf(tag: string): CodeLanguage | null {
  return NAMES[tag.trim().toLowerCase().split(/[\s:{,]/)[0] ?? ''] ?? null
}

/** The language a file name suggests. */
export function languageForPath(path: string): CodeLanguage | null {
  const name = path.split(/[\\/]/).pop()?.toLowerCase() ?? ''
  return NAMES[name.includes('.') ? name.slice(name.lastIndexOf('.') + 1) : name] ?? null
}

export function isDiffLanguage(tag: string): boolean { return /^(diff|patch)$/i.test(tag.trim().split(/\s/)[0] ?? '') }

export function colourCode(code: string, name: CodeLanguage | null): CodeToken[] {
  if (!name || !code || code.length > COLOUR_LIMIT) return code ? [{ kind: null, text: code }] : []
  const language: Language = LANGUAGES[name]
  const tokens: CodeToken[] = []
  const push = (kind: CodeKind | null, text: string) => {
    const last = tokens[tokens.length - 1]
    if (last && last.kind === kind) last.text += text
    else tokens.push({ kind, text })
  }
  let at = 0
  while (at < code.length) {
    let matched = false
    for (const [kind, pattern] of language.rules) {
      pattern.lastIndex = at
      const text = pattern.exec(code)?.[0]
      if (!text) continue
      push(kind === 'word' ? wordKind(text, code, at + text.length, language) : kind, text)
      at += text.length
      matched = true
      break
    }
    if (!matched) { push(null, code[at]!); at += 1 }
  }
  return tokens
}

function wordKind(text: string, code: string, end: number, language: Language): CodeKind | null {
  if (language.keywords.has(language.insensitive ? text.toLowerCase() : text)) return 'keyword'
  if (CONSTANTS.has(text)) return 'number'
  // A call, or a type written with a capital.
  if (language.keywords.size && (code[end] === '(' || (!language.insensitive && /^[A-Z][A-Za-z\d]*[a-z]/.test(text)))) return 'name'
  return null
}

/** The same colours for lines that belong together: a comment or a text that runs over several lines keeps its colour. */
export function colourLines(lines: readonly string[], language: CodeLanguage | null): CodeToken[][] {
  const out: CodeToken[][] = [[]]
  for (const token of colourCode(lines.join('\n'), language)) token.text.split('\n').forEach((text, index) => {
    if (index) out.push([])
    if (text) out.at(-1)!.push({ kind: token.kind, text })
  })
  return out
}
