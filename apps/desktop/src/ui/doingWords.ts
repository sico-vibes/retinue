// "Wait for the tests" is how an agent describes a command; while it runs the line reads "Waiting for the tests".
// Only verbs on this list are changed: a word that merely looks like one ("Address book") stays as it was written.
const KEEP = 'add apply await build bundle bump call check clean collect commit compare compile configure confirm convert copy count create delete deploy determine disable discover display download draw drop dump edit enable ensure examine execute explore extract fetch filter find fix follow format gather generate get grep identify inspect install investigate kill launch lint list load locate look make map measure merge monitor move open package parse patch plan post prepare print profile publish pull push put query read rebase rebuild record refresh reinstall remove rename render replace rerun reset restart restore retry revert review rewrite run save scan search see send set show sort split stage start stop strip submit summarise summarize swap sync tag take test trace trim try typecheck unpack update upgrade upload use validate verify view wait watch write analyse analyze'.split(' ')
const DOUBLED = new Set('commit drop format get map plan put rerun reset run scan set stop strip submit swap tag trim split grep'.split(' ').filter((verb) => verb !== 'grep'))
const VERBS = new Set(KEEP)

function gerund(verb: string) {
  if (DOUBLED.has(verb)) return `${verb}${verb.at(-1)}ing`
  if (verb.endsWith('e') && !verb.endsWith('ee')) return `${verb.slice(0, -1)}ing`
  return `${verb}ing`
}

export function doingWords(purpose: string): string {
  const first = /^[A-Za-z]+/.exec(purpose)?.[0] ?? ''
  const verb = first.toLowerCase()
  if (!VERBS.has(verb)) return purpose
  const word = gerund(verb)
  return `${word[0]!.toUpperCase()}${word.slice(1)}${purpose.slice(first.length)}`
}
