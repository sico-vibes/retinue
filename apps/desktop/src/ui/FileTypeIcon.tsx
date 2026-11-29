// A file's type at a glance, as an editor's file tree shows it (owner, 29 November 2026): the icon follows the
// extension and carries the language's usual colour. Decorative: the file name beside it says the same thing.
import { File, FileArchive, FileAudio, FileCode2, FileCog, FileImage, FileJson, FileLock, FileSpreadsheet, FileTerminal, FileText, FileVideo, type LucideIcon } from 'lucide-react'
import './fileTypeIcon.css'

type Kind = { icon: LucideIcon; tone: string }
const code = (tone: string): Kind => ({ icon: FileCode2, tone })
const BY_EXT: Record<string, Kind> = {
  ts: code('ts'), tsx: code('ts'), mts: code('ts'), cts: code('ts'),
  js: code('js'), jsx: code('js'), mjs: code('js'), cjs: code('js'),
  rs: code('rs'), go: code('go'), py: code('py'), rb: code('rb'), java: code('java'), kt: code('java'), swift: code('swift'),
  c: code('c'), h: code('c'), cpp: code('c'), hpp: code('c'), cs: code('cs'), php: code('php'),
  css: code('css'), scss: code('css'), less: code('css'), html: code('html'), vue: code('vue'), svelte: code('html'),
  sql: code('sql'),
  json: { icon: FileJson, tone: 'json' }, jsonc: { icon: FileJson, tone: 'json' },
  toml: { icon: FileCog, tone: 'config' }, yaml: { icon: FileCog, tone: 'config' }, yml: { icon: FileCog, tone: 'config' }, ini: { icon: FileCog, tone: 'config' }, env: { icon: FileCog, tone: 'config' },
  md: { icon: FileText, tone: 'md' }, mdx: { icon: FileText, tone: 'md' }, txt: { icon: FileText, tone: 'plain' }, rst: { icon: FileText, tone: 'md' },
  sh: { icon: FileTerminal, tone: 'shell' }, ps1: { icon: FileTerminal, tone: 'shell' }, bat: { icon: FileTerminal, tone: 'shell' }, cmd: { icon: FileTerminal, tone: 'shell' },
  png: { icon: FileImage, tone: 'image' }, jpg: { icon: FileImage, tone: 'image' }, jpeg: { icon: FileImage, tone: 'image' }, gif: { icon: FileImage, tone: 'image' }, webp: { icon: FileImage, tone: 'image' }, svg: { icon: FileImage, tone: 'image' }, ico: { icon: FileImage, tone: 'image' },
  mp4: { icon: FileVideo, tone: 'media' }, webm: { icon: FileVideo, tone: 'media' }, mov: { icon: FileVideo, tone: 'media' }, mp3: { icon: FileAudio, tone: 'media' }, wav: { icon: FileAudio, tone: 'media' },
  zip: { icon: FileArchive, tone: 'plain' }, gz: { icon: FileArchive, tone: 'plain' }, tar: { icon: FileArchive, tone: 'plain' },
  csv: { icon: FileSpreadsheet, tone: 'sheet' }, xlsx: { icon: FileSpreadsheet, tone: 'sheet' },
  lock: { icon: FileLock, tone: 'plain' },
}
const BY_NAME: Record<string, Kind> = { dockerfile: { icon: FileCog, tone: 'config' }, makefile: { icon: FileTerminal, tone: 'shell' }, '.gitignore': { icon: FileCog, tone: 'config' } }

export function fileKind(path: string): Kind {
  const name = (path.split(/[\\/]/).pop() ?? '').toLowerCase()
  if (BY_NAME[name]) return BY_NAME[name]
  const dot = name.lastIndexOf('.')
  return (dot >= 0 ? BY_EXT[name.slice(dot + 1)] : undefined) ?? { icon: File, tone: 'plain' }
}

export function FileTypeIcon({ path, size = 14 }: { path: string; size?: number }) {
  const { icon: Icon, tone } = fileKind(path)
  return <Icon size={size} className={`file-type-icon tone-${tone}`} aria-hidden="true" />
}
